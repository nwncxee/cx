using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The rows of <see cref="SendOracle"/>: records are marked and textures named, come, wait and go, and each frame is planned as
    /// <see cref="VkUploads"/> plans it. A copy of the device's table, sent only what the plan says, holds what every record asked for.</summary>
    internal static List<string> SendRows(Action<bool, string> expect)
    {
        const int Own = 200, Names = 40;
        const uint First = 2_000_000_000, White = First + Names, None = White + 1;
        const long FirstTable = 1L << 40;
        VkColourState s = _vkc;
        var was = (s.Dirty, s.DirtyN, s.DirtyAll, _recOwnCap);
        TexHandles[] rows = _dTexH.AsSpan(0, Own + MaxSkyDraws).ToArray();
        var index = new uint[Names];
        var said = new List<string>();
        var device = new uint[(Own + MaxSkyDraws) * TexHandles.MaterialSlots];
        int cap = Own + MaxSkyDraws, table = 1;
        long gen = 1;
        uint white = 0, none = 0, seed = 2463534242;
        int Any(int n) { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return (int)(seed % (uint)n); }
        void Seat(int name, uint at) { index[name] = at; RustHost.P19TexVkIndexSynthetic(First + (uint)name, at); }
        void Stand(uint w, uint b) { (white, none) = (w, b); RustHost.P19TexVkIndexSynthetic(White, w); RustHost.P19TexVkIndexSynthetic(None, b); }
        void Name(int slot, int map, int name) => _dTexH[slot][map] = name < 0 ? 0 : First + (uint)name;
        void Marks(params int[] slots) { foreach (int slot in slots) s.Dirty[s.DirtyN++] = slot; }
        static string List(IEnumerable<string> all) { string line = string.Join(' ', all); return line.Length == 0 ? "-" : line; }
        void Frame(string step, bool checks = true)
        {
            int[] marked = s.DirtyAll ? [.. Enumerable.Range(0, cap)] : [.. s.Dirty.AsSpan(0, s.DirtyN).ToArray().Where(i => i >= 0 && i < cap).Distinct()];
            SendTable.Sent sent = PlanSends(s, cap, s.DirtyAll, FirstTable + table, gen, White, None);
            (s.DirtyN, s.DirtyAll) = (0, false);
            expect((s.WhiteIndex, s.NullIndex) == (white, none), $"{step}: what stands for a texture is at {s.WhiteIndex} and {s.NullIndex}");
            var held = new Lent<uint>(sent.Places, cap * TexHandles.MaterialSlots);
            if (sent.Whole) held.AsSpan().CopyTo(device);
            foreach (SendTable.Run run in sent.Textures.AsSpan())
                held.AsSpan().Slice(run.First * TexHandles.MaterialSlots, run.Count * TexHandles.MaterialSlots).CopyTo(device.AsSpan(run.First * TexHandles.MaterialSlots));
            uint sum = 2166136261;
            foreach (uint v in device) sum = (sum ^ v) * 16777619;
            string wanted = List(Enumerable.Range(0, Names).Where(static k => RustHost.P19TexVkIsWanted(First + (uint)k)).Select(static k => $"{k}"));
            said.Add($"send\t{step}\t{(sent.Whole ? "whole" : "runs")} records {List(sent.Records.AsSpan().ToArray().Select(static r => $"{r.First}+{r.Count}"))} "
                     + $"textures {List(sent.Textures.AsSpan().ToArray().Select(static r => $"{r.First}+{r.Count}"))} holds {sum:x8} wanted {wanted}");
            if (!checks) return;
            (bool whole, SendTable.Run[] runs) = (sent.Whole, sent.Records.AsSpan().ToArray());
            int[] lost = [.. marked.Where(i => !whole && !runs.Any(r => i >= r.First && i < r.First + r.Count))];
            expect(lost.Length == 0, $"{step}: {lost.Length} marked records are not sent, the first {lost.FirstOrDefault()}");
            int wrong = marked.Count(i => Enumerable.Range(0, TexHandles.MaterialSlots).Any(k =>
                device[i * TexHandles.MaterialSlots + k] != (_dTexH[i][k] is var h && h != 0 && index[(int)(h - First)] is var at && at != 0 ? at : k == 0 ? white : none)));
            expect(wrong == 0, $"{step}: {wrong} marked records have another texture on the device");
        }
        try
        {
            (s.Dirty, s.DirtyN, s.DirtyAll, _recOwnCap) = (new int[256], 0, true, Own);
            _dTexH.AsSpan(0, cap).Clear();
            Stand(11, 12);
            for (int k = 0; k < Names; k++) Seat(k, k < 30 ? 100u + (uint)k : 0);
            for (int i = 0; i < Own; i++) { Name(i, 0, i % 30); if (i % 3 == 0) Name(i, 1, 29 - i % 30); }
            Frame("everything");
            Frame("nothing");
            Marks(5); Frame("one record, as it was");
            Name(5, 0, 7); Marks(5); Frame("one record, another texture");
            Marks(9, 3, 3, -1, 200000, 9, 7); Frame("marks in no order, twice, of nobody");
            Marks(10, 23, 37, 51, 1223); Frame("records with 12 and with 13 between them");
            foreach (int i in new[] { 20, 37, 55, 73 }) { Name(i, 2, 4); Marks(i); }
            Frame("textures with 16 and with 17 between them");
            foreach (int i in new[] { 100, 104, 108 }) Marks(i);
            Name(100, 3, 1); Name(108, 3, 1); Frame("one that keeps its textures between two");
            Name(60, 0, 35); Marks(60); Frame("a texture that waits for room");
            Marks(60); Frame("it still waits");
            Seat(35, 135); Marks(60); Frame("it has room");
            Marks(60); Frame("and is known");
            Seat(3, 503); gen++; Marks(3, 33); Frame("a texture moved");
            Seat(4, 504); Marks(4, 34); Frame("one moved and nobody said so", checks: false);
            gen++; Marks(4, 34); Frame("and now somebody does");
            Seat(8, 0); gen++; Marks(8, 38); Frame("a texture lost its room");
            Name(8, 0, -1); Marks(8); Frame("no texture");
            Stand(21, 12); Marks(8); Frame("another white");
            Stand(21, 22); Marks(9); Frame("another black");
            for (int i = 0; i < 100; i++) Marks(2 * i);
            Frame("every other record");
            for (int i = 0; i < 256; i++) Marks(i * 4);
            Frame("a full list");
            s.DirtyAll = true; Name(150, 5, 6); Frame("all are marked");
            table++; Array.Clear(device); s.DirtyAll = true; Frame("another table");
            table++; Array.Clear(device); s.DirtyAll = true; Frame("the device is lost", checks: false);   // the places of the table before are taken for known: the row says so
            for (int step = 0; step < 60; step++)
            {
                for (int n = Any(6); n > 0; n--)
                {
                    int i = Any(3) == 0 ? Own + Any(MaxSkyDraws) : Any(Own);
                    if (Any(2) == 0) Name(i, Any(TexHandles.MaterialSlots), Any(Names + 6) - 6);
                    Marks(i);
                }
                if (Any(6) == 0) { Seat(Any(Names), (uint)(Any(4) == 0 ? 0 : 600 + step)); gen++; s.DirtyAll |= true; }
                Frame($"any {step}");
            }
            // the table takes few records, so half of them are marked at once
            (cap, table) = (40, table + 1); Array.Clear(device); s.DirtyAll = true; Frame("a small table");
            for (int i = 0; i < 20; i++) Marks(i);
            Frame("half of it");
            for (int i = 0; i < 20; i++) Marks(i, i);
            Frame("half of it, twice");
            for (int i = 0; i < 21; i++) Marks(i);
            Name(39, 0, 2); Frame("more than half", checks: false);
        }
        finally
        {
            for (int k = 0; k < Names + 2; k++) RustHost.P19TexVkUnparkSynthetic(First + (uint)k);
            (s.Dirty, s.DirtyN, s.DirtyAll, _recOwnCap) = was;
            rows.CopyTo(_dTexH.AsSpan());
            SendTable.Forget();
            s.RecCap = 0;   // what the device has is of no table that is known
        }
        return said;
    }
}
