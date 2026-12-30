using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The rows of <see cref="SendOracle"/>: records are marked and textures named, come, wait and go, and each frame is planned as
    /// <see cref="VkUploads"/> plans it. A copy of the device's table, sent only what the plan says, holds what every record asked for.</summary>
    internal static List<string> SendRows(Action<bool, string> expect)
    {
        const int Own = 200, Names = 40;
        const uint First = 2_000_000_000, White = First + Names, None = White + 1, Clear = None + 1;
        const long FirstTable = 1L << 40;
        VkColourState s = _vkc;
        var was = (s.Dirty, s.DirtyN, s.DirtyAll, _recOwnCap);
        TexHandles[] rows = _dTexH.AsSpan(0, Own + MaxSkyDraws).ToArray();
        var index = new uint[Names];
        var said = new List<string>();
        var device = new uint[(Own + MaxSkyDraws) * TexHandles.MaterialSlots];
        int cap = Own + MaxSkyDraws, table = 1;
        long gen = 1;
        uint white = 0, clear = 0, none = 0, seed = 2463534242;
        int Any(int n) { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return (int)(seed % (uint)n); }
        void Seat(int name, uint at) { index[name] = at; RustHost.P19TexVkIndexSynthetic(First + (uint)name, at); }
        void Stand(uint w, uint c, uint b)
        {
            (white, clear, none) = (w, c, b);
            foreach ((uint name, uint at) in ((uint, uint)[])[(White, w), (Clear, c), (None, b)]) RustHost.P19TexVkIndexSynthetic(name, at);
        }
        void Name(int slot, int map, int name) => _dTexH[slot][map] = name < 0 ? 0 : First + (uint)name;
        void Marks(params int[] slots) { foreach (int slot in slots) s.Dirty[s.DirtyN++] = slot; }
        static string List(IEnumerable<string> all) { string line = string.Join(' ', all); return line.Length == 0 ? "-" : line; }
        void Frame(string step, bool checks = true)
        {
            int[] marked = s.DirtyAll ? [.. Enumerable.Range(0, cap)] : [.. s.Dirty.AsSpan(0, s.DirtyN).ToArray().Where(i => i >= 0 && i < cap).Distinct()];
            SendTable.Sent sent = PlanSends(s, cap, s.DirtyAll, FirstTable + table, gen, White, Clear, None);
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
                device[i * TexHandles.MaterialSlots + k] != (_dTexH[i][k] is var h && h != 0 && index[(int)(h - First)] is var at && at != 0 ? at : k != 0 ? none : _dTexH[i][0] != 0 ? clear : white)));
            expect(wrong == 0, $"{step}: {wrong} marked records have another texture on the device");
        }
        try
        {
            (s.Dirty, s.DirtyN, s.DirtyAll, _recOwnCap) = (new int[256], 0, true, Own);
            _dTexH.AsSpan(0, cap).Clear();
            Stand(11, 13, 12);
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
            Stand(21, 13, 12); Marks(8); Frame("another white");
            Stand(21, 13, 22); Marks(9); Frame("another black");
            for (int i = 0; i < 100; i++) Marks(2 * i);
            Frame("every other record");
            for (int i = 0; i < 256; i++) Marks(i * 4);
            Frame("a full list");
            s.DirtyAll = true; Name(150, 5, 6); Frame("all are marked");
            table++; Array.Clear(device); s.DirtyAll = true; Frame("another table");
            table++; Array.Clear(device); s.DirtyAll = true; Frame("the device is lost");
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
            for (int k = 0; k < Names + 3; k++) RustHost.P19TexVkUnparkSynthetic(First + (uint)k);
            (s.Dirty, s.DirtyN, s.DirtyAll, _recOwnCap) = was;
            rows.CopyTo(_dTexH.AsSpan());
            SendTable.Forget();
            s.RecCap = 0;   // what the device has is of no table that is known
        }
        return said;
    }

    /// <summary>What <see cref="VkSendRecords"/> writes is played into copies of the device's two buffers, which hold every record and texture that
    /// was marked after each frame, and nothing that was not said. Oracle: the records as they were written.</summary>
    internal static void SendCopies(ExtenderLog log, Action<bool, string> expect)
    {
        const int Own = 200, Names = 40, Maps = TexHandles.MaterialSlots;
        const uint First = 2_000_000_000;
        int cap = Own + MaxSkyDraws, was = _recOwnCap;
        DrawRecordBlock[] recordsWere = _dData.AsSpan(0, cap).ToArray();
        TexHandles[] namesWere = _dTexH.AsSpan(0, cap).ToArray();
        VkBackend? seated = VkTextures.Seated;
        Span<uint> records = MemoryMarshal.Cast<DrawRecordBlock, uint>(_dData.AsSpan(0, cap));
        int words = records.Length / cap;
        var cl = new CommandList("selfcheck-sends");
        uint stamp = 0;
        // the device's, as far as anything was copied to it
        uint[] haveRecords = [], haveMaps = [];
        // what was last said of each record
        var saidRecords = new uint[records.Length];
        var saidMaps = new uint[cap * Maps];

        void Change(int i)
        {
            Span<uint> all = MemoryMarshal.Cast<DrawRecordBlock, uint>(_dData.AsSpan(i, 1));
            for (int k = 0; k < all.Length; k++) all[k] = ++stamp;
            _dTexH[i] = default;
            _dTexH[i][0] = First + stamp / (uint)words % Names;
            _dTexH[i][Maps - 1] = First + (stamp / (uint)words + 7) % Names;
        }
        void Say(int i)
        {
            MemoryMarshal.Cast<DrawRecordBlock, uint>(_dData.AsSpan(i, 1)).CopyTo(saidRecords.AsSpan(i * words));
            Span<uint> maps = saidMaps.AsSpan(i * Maps, Maps);
            for (int k = 0; k < Maps; k++) maps[k] = _dTexH[i][k] is var h && h != 0 ? 100 + (uint)(h - First) : 0;
        }
        void Frame(string step, VkBackend vk, VkColourState s, bool whole, params int[] marked)
        {
            foreach (int i in marked) { Change(i); s.Dirty[s.DirtyN++] = i; }
            if (whole) for (int i = 0; i < cap; i++) Say(i);
            else foreach (int i in marked) Say(i);
            expect(VkSendRecords(vk, cl, s), $"{step}: the device refuses");
            expect(s.DirtyN == 0 && !s.DirtyAll, $"{step}: the marks are still there");
            CommandReader r = cl.TakePending();
            while (r.Next(out Op op))
            {
                if (op != Op.UpdateBuffer) { expect(false, $"{step}: {op} among the copies"); break; }
                UpdateBufferCmd u = r.Read<UpdateBufferCmd>();
                ReadOnlySpan<uint> bytes = MemoryMarshal.Cast<byte, uint>(r.Span<byte>(u.Bytes));
                bool named = u.Buffer == s.TexH;
                expect(named || u.Buffer == s.Records, $"{step}: a copy into another buffer");
                bytes.CopyTo((named ? haveMaps : haveRecords).AsSpan((int)(u.Offset / sizeof(uint))));
            }
            // a record between two that changed goes with them, as it was
            int lost = 0, from = -1;
            for (int i = 0; i < cap; i++)
            {
                if (haveRecords.AsSpan(i * words, words).SequenceEqual(saidRecords.AsSpan(i * words, words)) && haveMaps.AsSpan(i * Maps, Maps).SequenceEqual(saidMaps.AsSpan(i * Maps, Maps))) continue;
                lost++;
                if (from < 0) from = i;
            }
            expect(lost == 0, $"{step}: {lost} records are not on the device as they were marked, the first {from}");
            foreach (int i in whole ? [0, cap - 1] : marked)
                expect(RustHost.P19TexVkGetMeta((uint)_dTexH[i][0], out RustVkTexEntryMetaPod m) && m.Drawn == vk.Frame, $"{step}: the texture of record {i} is not said to be drawn");
        }
        (VkBackend, VkColourState) Device()
        {
            VkBackend vk = VkBackend.Headless(log, 64);
            VkTextures.DeviceForCheck(vk);
            for (int k = 0; k < Names; k++) RustHost.P19TexVkIndexSynthetic(First + (uint)k, 100u + (uint)k);
            (haveRecords, haveMaps) = (new uint[cap * words], new uint[cap * Maps]);
            return (vk, new VkColourState { Dev = vk });
        }
        try
        {
            _recOwnCap = Own;
            for (int i = 0; i < cap; i++) Change(i);
            (VkBackend vk, VkColourState s) = Device();
            Frame("the whole", vk, s, whole: true);
            Frame("nothing", vk, s, whole: false);
            Frame("the first", vk, s, whole: false, 0);
            Frame("the last", vk, s, whole: false, cap - 1);
            Frame("one alone", vk, s, whole: false, 90);
            Frame("two that lie together", vk, s, whole: false, 41, 42);
            Frame("two runs", vk, s, whole: false, 10, 11, 12, 150, 151);
            Frame("the first and the last", vk, s, whole: false, 0, 1, cap - 2, cap - 1);
            s.DirtyAll = true;
            for (int i = 0; i < cap; i += 3) Change(i);
            Frame("the whole again", vk, s, whole: true);
            // nobody marks a record for a device that changed
            (vk, s) = Device();
            s.DirtyAll = false;
            Frame("another device", vk, s, whole: true);
            Frame("and two runs on it", vk, s, whole: false, 7, 8, 60);
        }
        finally
        {
            VkTextures.DeviceForCheck(seated);
            for (int k = 0; k < Names; k++) RustHost.P19TexVkUnparkSynthetic(First + (uint)k);
            _recOwnCap = was;
            recordsWere.CopyTo(_dData.AsSpan());
            namesWere.CopyTo(_dTexH.AsSpan());
            SendTable.Forget();
        }
    }
}
