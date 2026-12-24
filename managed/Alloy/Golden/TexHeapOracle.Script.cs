using System;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    /// <summary>The rows <see cref="TexHeapOracle"/> compares.</summary>
    internal static List<string> HeapRows(ExtenderLog log) => new HeapScript(log).Run();

    /// <summary>A device's memory of a given size: it keeps the texels it is given, runs a readback's copies out of them, and
    /// refuses on cue. All it is asked is said, in order.</summary>
    private sealed class ScriptHeap(Action<string> say) : VkBackend.Heap
    {
        internal sealed class Image { public ImageDesc Desc; public byte[]?[] Levels = []; public long Bytes; public bool Spilled; }
        internal readonly Dictionary<uint, Image> Images = [];
        private readonly Dictionary<uint, byte[]> _buffers = [];
        private readonly Dictionary<uint, uint> _seats = [];
        private readonly List<uint> _staged = [], _moving = [];
        private uint _next, _nextSeat;
        private long _wanted;
        internal long Size = 1 << 30, Used, StagingLeft = 1 << 30, HostLeft = 1 << 30;
        /// <summary>A last try goes to system memory, as with the overflow policy on.</summary>
        internal bool Spills, Lane = true;
        /// <summary>The figure for an eviction that would not help.</summary>
        internal bool NoUse;
        internal int RefuseCreate, RefuseUpload, RefuseSubmit, RefuseWait, RefuseRead, RefuseSend;
        /// <summary>Uploads let through before the refusals start.</summary>
        internal int UploadsFirst;
        internal bool Quiet;
        /// <summary>Transfers the next poll finds done, the oldest first.</summary>
        internal int Finishes = int.MaxValue;
        /// <summary>Asked inside a readback's making, as a create there would ask it.</summary>
        internal Func<bool>? Inside;

        /// <summary>The word for a label that names a number, which the session's earlier textures decide.</summary>
        internal Func<string, string> Known = static l => l;

        internal int Buffers => _buffers.Count;
        internal int Seats => _seats.Count;
        internal int Moving => _moving.Count + _staged.Count;

        private void Say(string s) { if (!Quiet) say(s); }
        private static bool Spend(ref int n) { if (n <= 0) return false; n--; return true; }

        public override long Wanted => NoUse ? -1 : _wanted;

        public override uint Create(in ImageDesc d, bool lastTry)
        {
            long bytes = VkBackend.ImageBytes(d);
            string what = $"{Known(d.Label)} {d.Fmt} {d.W}x{d.H}x{d.Mips}{((d.Use & ImageUse.Grey) != 0 ? " grey" : "")}{(lastTry ? ", last try" : "")}";
            NoRoom = false;
            if (Spend(ref RefuseCreate)) { Say($"cannot make {what}"); return 0; }
            bool fits = Used + bytes <= Size, spill = !fits && lastTry && Spills;
            if (!fits && !spill)
            {
                NoRoom = true;
                _wanted = Used + bytes - Size;
                Say($"no room for {what}, {_wanted} short");
                return 0;
            }
            var i = new Image { Desc = d, Bytes = bytes, Spilled = spill, Levels = new byte[d.Mips][] };
            if (!spill) Used += bytes;
            Images[++_next] = i;
            Say($"i{_next} is {what}{(spill ? ", spilled" : "")}");
            return _next;
        }

        public override uint Readback(long want, long least, out long bytes)
        {
            bytes = want;
            if (Inside is { } ask) Say($"asked for room inside an eviction: {ask()}");
            while (bytes > (SharesHost ? Size - Used : HostLeft))
            {
                if (bytes <= least) { Say($"no readback of {want}, nor of {least}"); bytes = 0; return 0; }
                bytes = Math.Max(least, bytes / 2);
            }
            _buffers[++_next] = new byte[bytes];
            Say($"b{_next} reads {bytes} back of {want}, at least {least}");
            return _next;
        }

        public override bool Upload(uint image, int mip, ReadOnlySpan<byte> bytes)
        {
            bool ok = UploadsFirst-- > 0 || !Spend(ref RefuseUpload);
            Say($"i{image} level {mip} takes {bytes.Length} {DecodeScript.Sum(bytes)[..8]}{(ok ? "" : " and refuses")}");
            if (ok) Images[image].Levels[mip] = bytes.ToArray();
            return ok;
        }

        public override void GenerateMips(uint image)
        {
            Image i = Images[image];
            for (int l = 1; l < i.Desc.Mips; l++)
            {
                i.Levels[l] = new byte[VkBackend.LevelBytes(i.Desc, l)];
                Array.Fill(i.Levels[l]!, (i.Levels[0] ?? [7])[0]);
            }
            Say($"i{image} makes its mips");
        }

        public override uint Bind(uint image, uint sampler) { _seats[++_nextSeat] = image; Say($"i{image} sits at {_nextSeat} under s{sampler}"); return _nextSeat; }
        public override void Unbind(uint handle) => Say($"{handle} is empty{(_seats.Remove(handle) ? "" : " and was")}");

        private bool Gone(uint image)
        {
            if (!Images.Remove(image, out Image? i)) return false;
            if (!i.Spilled) Used -= i.Bytes;
            return true;
        }

        public override void Destroy(uint image) => Say($"i{image} goes{(Gone(image) ? "" : " and is not there")}");
        public override void DestroyNow(uint image, uint handle)
            => Say($"i{image} at {handle} goes now{(Gone(image) & _seats.Remove(handle) ? "" : " and is not there")}");
        public override void Free(uint buffer) { if (buffer != 0) Say($"b{buffer} goes{(_buffers.Remove(buffer) ? "" : " and is not there")}"); }

        /// <summary>The list's copies, made in the order it holds them.</summary>
        public override bool Submit(ReadOnlySpan<byte> list)
        {
            var r = new CommandReader(list);
            bool ok = !Spend(ref RefuseSubmit);
            var said = new StringBuilder();
            int n = 0;
            while (r.Next(out Op op))
            {
                if (op != Op.CopyImageToBuffer) { Say($"cannot run {op}"); return false; }
                CopyToBufferCmd c = r.Read<CopyToBufferCmd>();
                Image i = Images[c.Src.Value];
                bool blocks = i.Desc.Fmt.IsCompressed();
                int rowsOf = blocks ? (Math.Max(1, i.Desc.H >> c.From.Mip) + 3) / 4 : Math.Max(1, i.Desc.H >> c.From.Mip);
                long level = VkBackend.LevelBytes(i.Desc, c.From.Mip), pitch = level / rowsOf;
                int from = blocks ? c.From.Y / 4 : c.From.Y, rows = blocks ? (c.H + 3) / 4 : c.H;
                said.Append(CultureInfo.InvariantCulture, $"{(n++ > 0 ? ", " : "")}i{c.Src.Value} level {c.From.Mip} rows {from}+{rows} to {c.Offset}");
                (i.Levels[c.From.Mip] ?? new byte[level]).AsSpan((int)(from * pitch), (int)(rows * pitch)).CopyTo(_buffers[c.Dst.Value].AsSpan((int)c.Offset));
            }
            Say($"copies {(n > 6 ? $"{n} pieces {OracleHost.Digest(said.ToString())}" : said.ToString())}{(ok ? "" : " and refuses")}");
            return ok;
        }

        public override bool Wait() { bool ok = !Spend(ref RefuseWait); if (!ok) Say("the wait fails"); return ok; }

        public override bool Read(uint buffer, long offset, Span<byte> to)
        {
            if (Spend(ref RefuseRead)) { Say("the read fails"); return false; }
            _buffers[buffer].AsSpan((int)offset, to.Length).CopyTo(to);
            return true;
        }

        // ---- the transfer lane ----

        public override bool HasTransfer => Lane;
        public override bool HasStaging(long bytes) => bytes <= StagingLeft;

        public override bool Stage(uint image, int mip, ReadOnlySpan<byte> bytes)
        {
            bool ok = bytes.Length <= StagingLeft;
            Say($"i{image} level {mip} stages {bytes.Length} {DecodeScript.Sum(bytes)[..8]}{(ok ? "" : " and has no room")}");
            if (!ok) return false;
            StagingLeft -= bytes.Length;
            Images[image].Levels[mip] = bytes.ToArray();
            return true;
        }

        public override void Tag(uint tag) { _staged.Add(tag); Say($"t{tag} staged"); }
        public override void Cancel(uint image) => Say($"i{image}'s copies are dropped");

        public override bool Send(List<uint>? refused)
        {
            if (_staged.Count == 0) return true;
            bool ok = !Spend(ref RefuseSend);
            Say($"sends {_staged.Count}{(ok ? "" : " and refuses")}");
            if (ok) _moving.AddRange(_staged); else refused?.AddRange(_staged);
            _staged.Clear();
            return ok;
        }

        public override int Poll(List<uint> done)
        {
            int n = Math.Min(Finishes, _moving.Count);
            done.AddRange(_moving.GetRange(0, n));
            _moving.RemoveRange(0, n);
            return n;
        }
    }

    /// <summary>The fixed script: each scene has a device of its own.</summary>
    private sealed class HeapScript(ExtenderLog log)
    {
        private readonly List<string> _rows = [];
        private readonly StringBuilder _said = new();
        private readonly List<uint> _names = [];
        private readonly Dictionary<uint, string> _was = [];
        private readonly SamplerDesc _smooth = VkSampler(false, false, true), _hard = VkSampler(true, true, true);
        private long[] _stats = [];
        private string _scene = "";
        private VkBackend _vk = null!;
        private ScriptHeap _heap = null!;
        private OracleHost _on = null!;

        internal List<string> Run()
        {
            Scene("made", Made);
            Scene("evicted", Evicted);
            Scene("pieces", Pieces);
            Scene("spare", Spare);
            Scene("refused eviction", RefusedEviction);
            Scene("back", Back);
            Scene("copies", Copies);
            Scene("forgotten", Forgotten);
            Scene("jobs", Jobs);
            Scene("transfers", Transfers);
            Scene("steps", Steps);
            Scene("palette", Palette);
            Scene("registry", Registry);
            Scene("loss", Loss);
            Scene("churn", Churn);
            return _rows;
        }

        private void Scene(string name, Action play)
        {
            _scene = name;
            _said.Clear(); _names.Clear(); _was.Clear();
            ExtenderLog? was = _log;
            using (_on = new OracleHost(Say))
            {
                _stand.Device = null;
                Lend();
                try { _log ??= log; play(); }
                finally
                {
                    _log = was;
                    _vkDevice.DropTransfers();
                    VkTextures.LendForCheck(null);
                }
            }
        }

        private void Lend(bool shares = false)
        {
            _vk = VkBackend.Headless(log, 64);
            _vk.Fake!.Heap = _heap = new ScriptHeap(Say) { SharesHost = shares, Frame = 1000, Known = Known };
            VkTextures.LendForCheck(_vk);
            _stats = Stats();
        }

        private string Known(string label)
        {
            if (!label.StartsWith("owned ", StringComparison.Ordinal)) return label;
            int k = _names.IndexOf(uint.Parse(label.AsSpan(6), CultureInfo.InvariantCulture));
            return k < 0 ? "owned" : $"owned n{k}";
        }

        private void Say(string what) => _said.Append(_said.Length == 0 ? "" : ", ").Append(what);

        private static long[] Stats()
        {
            RustVkTexStatsSnap s = RustHost.P19TexVkStatsSnap();
            return [s.Mirrored, s.Refused, s.Evictions, s.Gen, s.MutateGen, s.WorldMutateGen];
        }

        private static readonly string[] StatNames = ["mirrored", "refused", "evictions", "gen", "mutate", "world mutate"];

        /// <summary>One row: what was asked and answered, then the names whose words moved and the sums.</summary>
        private void Step(string name)
        {
            string said = _said.Length == 0 ? "-" : _said.ToString();
            _said.Clear();
            if (said.Length > 1500) said = $"{said[..500]} .. {said[^200..]} ({said.Length} characters, {OracleHost.Digest(said)})";
            _rows.Add($"asks\t{_scene}: {name}\t{said}");
            var s = new StringBuilder();
            for (int k = 0; k < _names.Count; k++)
            {
                string now = NameSays(_names[k]);
                if (_was.TryGetValue(_names[k], out string? old) && old == now) continue;
                _was[_names[k]] = now;
                s.Append(s.Length == 0 ? "" : "; ").Append(CultureInfo.InvariantCulture, $"n{k} ").Append(now);
            }
            (long bytes, int kept) = VkTextures.ParkedForCheck();
            s.Append(CultureInfo.InvariantCulture, $"{(s.Length == 0 ? "" : "; ")}waiting {VkTextures.Waiting} keeping {bytes} under {kept}; device {_heap.Used} in {_heap.Images.Count}, {_heap.Seats} seats, {_heap.Buffers} buffers");
            long[] n = Stats();
            for (int i = 0; i < n.Length; i++) if (n[i] != _stats[i]) s.Append(CultureInfo.InvariantCulture, $", {StatNames[i]} {n[i] - _stats[i]}");
            _stats = n;
            _rows.Add($"names\t{_scene}: {name}\t{s}");
        }

        private string NameSays(uint gl)
        {
            if (!RustHost.P19TexVkGetMeta(gl, out RustVkTexEntryMetaPod m)) return "gone";
            string drawn = m.Drawn == long.MinValue ? "never" : m.Drawn.ToString(CultureInfo.InvariantCulture);
            return m.ImageId != 0 ? $"i{m.ImageId} at {m.Handle} s{m.SamplerId} bytes {m.Bytes} drawn {drawn}{Texels(m.ImageId)}"
                 : $"waits, bytes {m.Bytes} s{m.SamplerId} drawn {drawn} due {m.RetryAt}{(m.Wanted != 0 ? " wanted" : "")}{(m.GenMips != 0 ? " makes mips" : "")}";
        }

        private string Texels(uint image)
        {
            if (!_heap.Images.TryGetValue(image, out ScriptHeap.Image? i)) return " NOT ON THE DEVICE";
            var all = new List<byte>();
            foreach (byte[]? l in i.Levels) all.AddRange(l ?? []);
            return $" holds {all.Count} {DecodeScript.Sum(CollectionsMarshal.AsSpan(all))[..8]}";
        }

        private int Name() { _names.Add(VkTextures.NewName()); return _names.Count - 1; }

        /// <summary>A texture of its own texels, <paramref name="mips"/> levels of them, or the first and the device's mips.</summary>
        private int Make(Format f, int w, int h, int mips, bool genMips = false, int into = -1)
        {
            int k = into < 0 ? Name() : into;
            var d = new ImageDesc(ImageKind.Tex2D, f, w, h, 1, mips, 1, 1, ImageUse.Sampled, "");
            VkTextures.Create(_vk, _names[k], f, w, h, mips, f == Format.R8, in _smooth, $"tex {k}");
            for (int l = 0; l < (genMips ? 1 : mips); l++) Say(VkTextures.Upload(_vk, _names[k], l, Texels(k, l, VkBackend.LevelBytes(d, l))) ? "in" : "not in");
            if (genMips) VkTextures.GenerateMips(_vk, _names[k]);
            Hold(k);
            return k;
        }

        private static byte[] Texels(int seed, int level, long n)
        {
            var b = new byte[n];
            uint r = (uint)(seed * 977 + level * 31 + 1);
            for (int i = 0; i < b.Length; i++) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; b[i] = (byte)(r >> 9); }
            return b;
        }

        /// <summary>Drawn each on a frame of its own: which of two drawn on one frame goes first is the table's own order, and
        /// that hangs on the numbers of the names.</summary>
        private void Hold(params int[] of) { foreach (int k in of) { _heap.Frame++; VkTextures.Held(_names[k]); } }

        private void HoldAll() { for (int k = 0; k < _names.Count; k++) Hold(k); }

        private void Draw(params int[] of) { foreach (int k in of) { _heap.Frame++; Drawn(k); } }

        private void Drawn(int k) => Say($"n{k} draws at {VkTextures.Index((int)_names[k])}");

        /// <summary>The frame ends <paramref name="n"/> times.</summary>
        private void Ends(int n = 1) { for (; n > 0; n--) { _heap.Frame++; _vk.Residents!.FrameEnd(); } }

        // ---- the scenes ----

        private void Made()
        {
            Make(Format.Rgba8, 16, 8, 5); Make(Format.Bc1, 20, 12, 5); Make(Format.Bc3, 8, 8, 1); Make(Format.R8, 7, 5, 3); Make(Format.Rg8, 4, 4, 3);
            Step("five kinds");
            int never = Name();
            VkTextures.Create(_vk, _names[never], Format.Rgba8, 4, 4, 1, false, in _smooth, "never drawn");
            Step("one that is not drawn");
            int g = Make(Format.Rgba8, 16, 16, 5, genMips: true);
            Step("mips made on the device");
            Make(Format.Rgba8, 8, 8, 1, into: g);
            Step("a second image under a name");
            Make(Format.Rgba8, 0, 8, 1); Make(Format.Rgba8, 8, 8, 0);
            Step("no side, no level");
            _heap.RefuseCreate = 1;
            Make(Format.Rgba8, 8, 8, 1);
            Step("the device cannot make it");
            Say($"level 9 {VkTextures.Upload(_vk, _names[0], 9, new byte[4])}, level -1 {VkTextures.Upload(_vk, _names[0], -1, new byte[4])}, a name nobody has {VkTextures.Upload(_vk, 5, 0, new byte[4])}");
            _heap.RefuseUpload = 1;
            Say($"refused {VkTextures.Upload(_vk, _names[0], 0, new byte[4])}");
            Step("levels that do not go up");
        }

        private void Fill(int n, int side = 32, int mips = 6)
        {
            for (int i = 0; i < n; i++) { Make(i % 3 == 1 ? Format.Bc3 : Format.Rgba8, side, side, mips); _heap.Frame += 3; Draw(i); }
        }

        private void Evicted()
        {
            Fill(5);
            Step("five, drawn in turn");
            _heap.Size = _heap.Used + 1000;
            Draw(0);
            Make(Format.Rgba8, 32, 32, 6);
            Step("a sixth puts out the one drawn longest ago");
            Hold(2, 3);
            Make(Format.Rgba8, 32, 32, 6);
            Step("held ones stay while their frame is new");
            _heap.Frame += 5;
            Make(Format.Rgba8, 64, 64, 1);
            Step("a big one puts out several");
            Say($"image {VkTextures.Image((int)_names[1]).Value} resident {VkTextures.Resident(_names[1])} has {VkTextures.Has(_names[1])} bytes {VkTextures.Bytes(_names[1])} plain {VkTextures.ResidentImage(_names[1]).Value}");
            Step("one that waits, asked about");
            _heap.NoUse = true;
            Make(Format.Rgba8, 64, 64, 1);
            Step("an eviction would not help");
            _heap.NoUse = false; _heap.Spills = true;
            HoldAll();
            Make(Format.Rgba8, 64, 64, 1);
            Step("none idle, and the last try spills");
            _heap.Spills = false;
            Make(Format.Rgba8, 64, 64, 1);
            Step("none idle, and it waits with its texels");
            Make(Format.Rgba8, 64, 64, 7, genMips: true);
            Step("one that waits is to make its mips");
        }

        private void Pieces()
        {
            Fill(4, 64, 7);
            _heap.Frame += 9; _said.Clear();
            Step("four of them");
            VkTextures.CapReadbackForCheck(5000);
            Say($"evicts {_vk.Residents!.Evict(40000)}");
            Step("through a readback of 5000 bytes");
            Draw(0, 1, 2, 3);
            Ends();
            Step("and back, whole");
            VkTextures.CapReadbackForCheck(long.MaxValue);
            HoldAll(); // those that came back at one frame's end were drawn on one frame
            _heap.Frame += 9; _heap.HostLeft = 70000;
            Make(Format.Bc3, 512, 256, 2);
            _heap.Frame += 9; _said.Clear();
            Say($"evicts {_vk.Residents.Evict(1 << 20)}");
            Step("through the largest readback there is");
            _heap.HostLeft = 100;
            Draw(0, 1, 2, 3, 4); Ends(); HoldAll(); _heap.Frame += 9; _said.Clear();
            Say($"evicts {_vk.Residents.Evict(1 << 20)}");
            Step("no readback at all");
            _heap.HostLeft = 1 << 30;
            _heap.Inside = () => _vk.Residents!.Evict(1);
            Say($"evicts {_vk.Residents.Evict(1)}, nothing {_vk.Residents.Evict(0)}");
            Step("an eviction asked for inside one");
        }

        private void Spare()
        {
            VkTextures.LendForCheck(null);
            Lend(shares: true);
            Step("a card that shares its memory keeps one");
            Fill(3, 64, 7);
            _heap.Frame += 9; _said.Clear();
            _heap.Size = _heap.Used + 50;
            Say($"evicts {_vk.Residents!.Evict(30000)}");
            Step("and a full one evicts through it");
            VkTextures.LendForCheck(null);
            Step("which goes with the device");
        }

        private void RefusedEviction()
        {
            Fill(4, 64, 7);
            VkTextures.CapReadbackForCheck(30000);
            foreach ((string name, Action cue) in ((string, Action)[])[
                         ("the submit is refused", () => _heap.RefuseSubmit = 1), ("the wait fails", () => _heap.RefuseWait = 1), ("the first read fails", () => _heap.RefuseRead = 1)])
            {
                _heap.Frame += 9; _said.Clear();
                cue();
                Say($"evicts {_vk.Residents!.Evict(60000)}");
                Step(name);
            }
            _heap.Frame += 9;
            VkTextures.FailReadsForCheck(true);
            Say($"evicts {_vk.Residents!.Evict(60000)}");
            VkTextures.FailReadsForCheck(false);
            Step("every read fails");
        }

        private void Back()
        {
            Fill(4); _heap.Frame += 9;
            Say($"evicts {_vk.Residents!.Evict(1 << 20)}");
            Step("all four out");
            Ends(3);
            Step("none was asked for, so none comes back");
            Draw(2); Ends();
            Step("the one drawn comes back");
            Draw(0, 1); _heap.RefuseCreate = 1; Ends();
            Step("one cannot be made");
            Ends(VkBackend.MoveBackPeriod - 1);
            Step("not before its time");
            Draw(0, 1); Ends();
            Step("then it comes back");
            Draw(3); _heap.UploadsFirst = 2; _heap.RefuseUpload = 1; Ends();
            Step("a level is refused on the way back");
            Ends(VkBackend.MoveBackPeriod); _heap.UploadsFirst = 0;
            Step("and it is whole the next time");
            _heap.Size = _heap.Used;
            HoldAll();
            Make(Format.Rgba8, 16, 16, 5, genMips: true);
            Draw(4); Ends();
            Step("a new one waits, wanted");
            _heap.Size = 1 << 30;
            Ends(VkBackend.MoveBackPeriod);
            Step("room, and it comes with its mips to make");
        }

        private void Copies()
        {
            int a = Make(Format.Rgba8, 16, 16, 5);
            Draw(a);
            int b = Name();
            Say($"copied {VkTextures.Clone(_names[a], _names[b], in _hard)}");
            Step("one image under two names and samplers");
            _heap.Frame += 9;
            Say($"evicts {_vk.Residents!.Evict(100)}");
            Step("a shared image is not put out");
            VkTextures.Forget(_names[a]);
            Step("the first name goes");
            Draw(b); _heap.Frame += 9;
            Say($"evicts {_vk.Residents!.Evict(100)}");
            int c = Name();
            Say($"copied {VkTextures.Clone(_names[b], _names[c], in _hard)}, of nothing {VkTextures.Clone(7, _names[c], in _hard)}");
            Step("one that waits is not copied, and is wanted");
            Ends();
            int d = Make(Format.Bc1, 8, 8, 1);
            Say($"copied {VkTextures.Clone(_names[b], _names[d], in _smooth)}");
            Step("over a name that had an image");
            VkTextures.Forget(_names[b]); VkTextures.Forget(_names[d]); VkTextures.Forget(_names[d]);
            Step("both names go, one twice");
        }

        private void Forgotten()
        {
            Fill(3); _heap.Frame += 9;
            _vk.Residents!.Evict(10000);
            Step("some out");
            foreach (uint n in _names) VkTextures.Forget(n);
            Step("all forgotten: nothing is kept");
            _heap.Size = 100;
            int k = Make(Format.Rgba8, 16, 16, 5);
            Step("one that waits from the start");
            Make(Format.Rgba8, 4, 4, 1, into: k);
            Step("its name made again, small enough");
        }

        /// <summary>A file decoded as a worker decodes it.</summary>
        private static Job Decoded(string resref, byte[] file, ushort type, Ask ask = Ask.None, string? txi = null)
        {
            Job j = DecodeScript.Asked(type == PltResType ? TexKind.Plt : TexKind.Plain, type, ask, resref, txi);
            TexRegistry.Decode(j, file);
            return j;
        }

        private static IEnumerable<(string Name, Func<Job> Make)> Kinds()
        {
            yield return ("blocks", static () => Decoded("a", new DecodeScript().Ms(894720068, 16, 8, 5, 5), DdsResType));
            yield return ("one-channel blocks", static () => Decoded("b", new DecodeScript().Ms(826889281, 16, 8, 5, 5), DdsResType));
            yield return ("a preview", static () => Decoded("c", new DecodeScript().Ms(894720068, 128, 64, 8, 8), DdsResType, Ask.Fast));
            yield return ("a PLT", static () => Decoded("d", DecodeScript.PltFile(8, 8, 10, false, Texels(3, 0, 128)), PltResType));
            yield return ("a chain", static () => Decoded("e", DecodeScript.TgaFile(2, 16, 16, 32, 0, Texels(4, 0, 1024)), TgaResType));
            yield return ("a grey chain", static () => Decoded("f", DecodeScript.TgaFile(3, 16, 16, 8, 0, Texels(5, 0, 256)), TgaResType));
            yield return ("one level", static () => Decoded("g", DecodeScript.TgaFile(2, 16, 16, 32, 0, Texels(4, 0, 1024)), TgaResType, Ask.NoMip));
            yield return ("one grey level", static () => Decoded("h", DecodeScript.TgaFile(3, 1, 1, 8, 0, Texels(5, 0, 1)), TgaResType, Ask.NoMip | Ask.Nearest));
            yield return ("a sheet of three channels", static () => Decoded("i", DecodeScript.TgaFile(2, 16, 16, 24, 0, Texels(6, 0, 768)), TgaResType, Ask.None, "numx 2\nnumy 2\n"));
            yield return ("encoded", static () => Decoded("j", DecodeScript.TgaFile(2, 64, 64, 32, 0, Texels(7, 0, 16384)), TgaResType));
            yield return ("a format Vulkan has none of", static () => { Job j = Decoded("k", new DecodeScript().Ms(894720068, 16, 8, 5, 5), DdsResType); j.GlFmt = 1; return j; });
        }

        private void Uploads(string name, Func<Job> make)
        {
            Job j = make();
            uint n = _vkDevice.Upload(j, out string? why);
            _names.Add(n);
            Say(why ?? "up");
            Step(name);
            DecodeScript.Free(j);
        }

        private void Jobs()
        {
            foreach ((string name, Func<Job> make) in Kinds())
            {
                Uploads(name, make);
                _heap.RefuseCreate = 1;
                Uploads($"{name}, refused", make);
                _heap.UploadsFirst = name is "one level" or "one grey level" or "a sheet of three channels" ? 0 : 1; _heap.RefuseUpload = 1;
                Uploads($"{name}, a level refused", make);
                _heap.RefuseUpload = _heap.UploadsFirst = 0;
                long size = _heap.Size;
                _heap.Size = _heap.Used; _heap.NoUse = true;
                Uploads($"{name}, with no room", make);
                _heap.Size = size; _heap.NoUse = false;
                VkTextures.Index((int)_names[^1]); Ends(VkBackend.MoveBackPeriod);
                Step($"{name}, and then with it");
            }
        }

        private void Transfers()
        {
            var done = new List<uint>();
            Say($"renewed {_vkDevice.Renewed()}, again {_vkDevice.Renewed()}, lane {_vkDevice.HasTransfer}, room {_vkDevice.HasRoom(1 << 20)}");
            uint tag = 0;
            string Begin(Job j)
            {
                int k = Name();
                string? why = _vkDevice.Begin(j, _names[k], ++tag, out bool parked, out bool noStaging);
                DecodeScript.Free(j);
                return $"t{tag} n{k} {why ?? "begun"}{(parked ? " parked" : "")}{(noStaging ? " no staging" : "")}";
            }
            foreach ((string name, Func<Job> make) in Kinds())
            {
                Job j = make();
                if (!AsyncTransferEligible(j)) { Say("not for the lane"); Step(name); DecodeScript.Free(j); continue; }
                Say(Begin(j)); Step($"{name}, staged");
                _vkDevice.Submit(done); _vkDevice.Poll(done);
                Say($"done {done.Count}, seated {_vkDevice.Complete(tag)}, again {_vkDevice.Complete(tag)}"); done.Clear();
                Step($"{name}, seated");
                _heap.StagingLeft = 150; Say(Begin(make())); _heap.StagingLeft = 1 << 30;
                Step($"{name}, no staging for all of it");
                _heap.RefuseCreate = 1; Say(Begin(make())); _heap.RefuseCreate = 0;
                Step($"{name}, refused");
                long size = _heap.Size;
                _heap.Size = _heap.Used; _heap.NoUse = true; Say(Begin(make())); _heap.Size = size; _heap.NoUse = false;
                Step($"{name}, no room on the device");
            }
            (_, Func<Job> first) = System.Linq.Enumerable.First(Kinds());
            Say(Begin(first())); _vkDevice.Abandon(tag); _vkDevice.Abandon(tag);
            Step("nobody wants it any more");
            Say(Begin(first())); _heap.RefuseSend = 1; _vkDevice.Submit(done);
            Say($"handed back {done.Count}"); done.Clear();
            Step("the queue refuses");
            Say(Begin(first())); _vkDevice.DropTransfers();
            Say($"seated {_vkDevice.Complete(tag)}, renewed {_vkDevice.Renewed()}");
            Step("the transfers are dropped");
        }

        private void Steps()
        {
            int k = Make(Format.Rgba8, 8, 8, 4, genMips: true);
            TexMotion.Sheet c = TexMotion.Sheet.Of(Texels(9, 0, 768), 8, 8, 3, 16, 2, mip: true);
            int steps = 0, warps = 0;
            void Show(TexMotion.Sheet cell, int frame, TexMotion.Ripple ripple)
            {
                VkTextures.Moved m = VkTextures.ShowForCheck(_vk, _names[k], cell, frame, ripple);
                (steps, warps) = (steps + m.Cells, warps + m.Warps);
            }
            for (int frame = 0; frame < 4; frame++) Show(c, frame, default);
            Say($"steps {steps}");
            Step("four cells of a sheet");
            Job j = Decoded("w", DecodeScript.TgaFile(2, 8, 8, 32, 0, Texels(10, 0, 256)), TgaResType, Ask.None, "proceduretype arturo\ndistort 1\n");
            Show(default, 0, j.Ripple);
            Say($"warps {warps}");
            Step("a warp");
            _heap.Frame += 9; VkTextures.Held(_names[k]); _heap.Frame += 9;
            Say($"evicts {_vk.Residents!.Evict(100)}");
            Show(c, 1, j.Ripple);
            Say($"steps {steps}, warps {warps}");
            Step("one that waits is neither stepped nor wanted");
            c.Free();
            DecodeScript.Free(j);
        }

        private void Palette()
        {
            var copy = new PltPalettes.VkCopy();
            byte[] rgba = Texels(11, 0, PltPalettes.Height * PltPalettes.RowBytes);
            void Send(string name, long sends)
            {
                PltPalettes.SendVk(_vk, ref copy, "palette", rgba, sends);
                Say($"holds {copy.Sends} refused {copy.Refused} again at {copy.RetryAt}");
                Step(name);
            }
            _heap.RefuseCreate = 1;
            Send("its image is refused", 1);
            Send("not again at once", 1);
            _heap.Frame += VkBackend.MoveBackPeriod;
            _heap.RefuseUpload = 1;
            Send("again a period on, and the upload is refused", 1);
            _heap.RefuseUpload = 1;
            Send("a newer one waits for nothing", 2);
            Send("which is refused too", 2);
            _heap.Frame += VkBackend.MoveBackPeriod;
            Send("and goes up", 2);
        }

        /// <summary>The registry over the device's memory: the files are real, and the workers are the script.</summary>
        private void Registry()
        {
            _stand.Decode = j => { TexRegistry.Decode(j, new DecodeScript().Ms(894720068, 64, 64, 7, 7)); return null; };
            _heap.Size = 5488 * 6;
            var ids = new List<TexId>();
            void Frame() { _on.Work(); Drain(); Tick(); Ends(); }
            string All()
            {
                var s = new StringBuilder();
                foreach (TexId id in ids) s.Append(' ').Append(TryDrawable(id, out uint n, out _) && VkTextures.Index((int)n) != 0 ? 'x' : StateOf(id) == TexState.Loading ? 'l' : TryDrawable(id, out _, out _) ? 'w' : '-');
                return s.ToString();
            }
            for (int k = 0; k < 10; k++)
            {
                string name = $"orc_h{k}";
                _on.Files[name] = new OracleFile { Bytes = 5616 };
                ids.Add(Acquire(name));
                Frame(); Frame();
                Say($"draws{All()}");
                Step($"texture {k}");
            }
            Release(ids[0]); Release(ids[1]); Release(ids[2]);
            _heap.Size = 5488 * 7;
            for (int n = 0; n < 3; n++) { Frame(); Say($"draws{All()}"); }
            Step("three let go, room for one more");
            Forget("orc_h0"); Forget("orc_h1");
            for (int n = 0; n < 4; n++) { Frame(); _heap.Frame += VkBackend.MoveBackPeriod; Say($"draws{All()}"); }
            Step("two forgotten: the ones that wait come back");
            foreach (TexId id in ids.GetRange(3, 7)) Release(id);
            for (int k = 2; k < 10; k++) Forget($"orc_h{k}");
            for (int n = 0; n < 4; n++) Frame();
            Step("all gone: nothing is held anywhere");
        }

        private void Loss()
        {
            Fill(4); _heap.Frame += 9;
            _vk.Residents!.Evict(5000);
            Step("one out, three in");
            Lend();
            Step("another device: the names are gone and nothing is kept");
            Draw(0); Ends(2);
            Make(Format.Rgba8, 8, 8, 1);
            Step("and it takes new ones");
        }

        /// <summary>Long mixed use against what the script itself knows each name must hold.</summary>
        private void Churn()
        {
            var rng = new Random(20240607);
            int Upto(int n) => rng.Next(n);
            _heap.Size = 40000;
            _heap.Quiet = true;
            var want = new Dictionary<uint, byte[]>();
            int wrong = 0, seen = 0, waits = 0;
            for (int part = 0; part < 6; part++)
            {
                for (int step = 0; step < 1500; step++)
                {
                    int what = Upto(20);
                    if (what < 5 || want.Count == 0)
                    {
                        int side = 4 << Upto(4);
                        var d = new ImageDesc(ImageKind.Tex2D, Format.Rgba8, side, side, 1, 1, 1, 1, ImageUse.Sampled, "");
                        uint gl = VkTextures.NewName();
                        VkTextures.Create(_vk, gl, d.Fmt, side, side, 1, false, in _smooth, "churn");
                        byte[] px = Texels(step + part * 1500, 0, VkBackend.LevelBytes(d, 0));
                        if (VkTextures.Upload(_vk, gl, 0, px)) want[gl] = px; else VkTextures.Forget(gl);
                        _heap.Frame++;
                        VkTextures.Held(gl);
                    }
                    else
                    {
                        uint gl = System.Linq.Enumerable.ElementAt(System.Linq.Enumerable.Order(want.Keys), Upto(want.Count));
                        if (what < 8) { VkTextures.Forget(gl); want.Remove(gl); }
                        else if (what == 8) _vk.Residents!.Evict(1 + Upto(20000));
                        else if (what == 9) { if (Upto(2) == 0) _heap.RefuseUpload = 1; else _heap.RefuseSubmit = 1; }
                        else { _heap.Frame++; VkTextures.Index((int)gl); }
                    }
                    _heap.Frame += Upto(4) == 0 ? 60 : 0;
                    Ends();
                    _heap.RefuseUpload = _heap.RefuseSubmit = 0;
                    foreach ((uint gl, byte[] px) in want)
                    {
                        uint img = VkTextures.ResidentImage(gl).Value;
                        if (img == 0) { waits++; continue; }
                        seen++;
                        if (!_heap.Images[img].Levels[0].AsSpan().SequenceEqual(px)) wrong++;
                    }
                }
                Say($"{want.Count} names, {seen} looked at, {wrong} with other texels, {waits} waiting");
                Step($"part {part}");
            }
            foreach (uint gl in want.Keys) VkTextures.Forget(gl);
            Step("all forgotten");
        }
    }
}
