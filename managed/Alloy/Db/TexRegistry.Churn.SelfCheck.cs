using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

/// <summary>A long session over the whole path of a texture, on a device that runs out of memory and refuses at random.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>Found test: whatever a session does to its textures, one that is held shows its own file once things calm down, and
    /// nothing is left behind when all is let go. Oracle: a model of which version of which file each reference may show.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void PathChurnSelfCheck(ExtenderLog log)
    {
        const string Name = "TexRegistry.PathChurn.SelfCheck";
        var check = new Checker(log, Name);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would take the session's textures off its device"); return; }
        long started = Stopwatch.GetTimestamp();
        (int Jobs, int Notes) seats = SeatsTaken();
        int moving = TexMotion.Alive;
        string did;
        using (var play = new PathChurn(log, check)) did = play.Run();
        check.Expect(SeatsTaken() == seats, $"{SeatsTaken()} seats of jobs and notes taken after it, {seats} before");
        check.Expect(TexMotion.Alive == moving, $"{TexMotion.Alive} sheets and ripples alive after it, {moving} before");
        log.Info(check.Ok ? $"{Name}: passed ({did}, {Stopwatch.GetElapsedTime(started).TotalMilliseconds:F0} ms)" : $"{Name}: FAILED ({did})");
    }

    private sealed class PathChurn : IDisposable
    {
        private const int Names = 36, Rounds = 6, Steps = 500;

        /// <summary>One reference, and the oldest version of its file it may show.</summary>
        private sealed class Ref { public TexId Id; public int File; public int From; }

        private readonly ExtenderLog _to;
        private readonly Checker _check;
        private readonly Random _rng = new(20241224);
        private readonly OracleHost _on = new(static _ => { });
        private readonly List<Ref> _held = [];
        private readonly byte[][][] _files = new byte[Names][][];
        private readonly int[] _now = new int[Names], _oldest = new int[Names];
        private readonly HashSet<int> _toReset = [];
        private readonly SortedDictionary<string, long> _did = new(StringComparer.Ordinal);
        private readonly ExtenderLog? _logWas = _log;
        private VkBackend _vk = null!;
        private ScriptHeap _heap = null!;

        internal PathChurn(ExtenderLog to, Checker check)
        {
            (_to, _check) = (to, check);
            _log = null;
            _stand.Device = null;
            _stand.Decode = Read;
            for (int f = 0; f < Names; f++) { _files[f] = []; Rewrite(f); _oldest[f] = _now[f]; }
            Lend();
        }

        public void Dispose()
        {
            VkTextures.CapReadbackForCheck(long.MaxValue);
            _vkDevice.DropTransfers();
            VkTextures.LendForCheck(null);
            _on.Dispose();
            _log = _logWas;
        }

        private int Upto(int n) => _rng.Next(n);
        private void Did(string what, long n = 1) { if (n != 0) _did[what] = _did.GetValueOrDefault(what) + n; }
        private static string Called(int f) => $"churn_{f}";

        private void Lend()
        {
            _vk = VkBackend.Headless(_to, 64);
            _vk.Fake!.Heap = _heap = new ScriptHeap(static _ => { }) { Quiet = true, Frame = _heap?.Frame ?? 1000, SharesHost = Upto(2) == 0, Lane = Upto(4) != 0 };
            VkTextures.LendForCheck(_vk);
        }

        // ---- the files ----

        private enum What { Blocks, Texels, Grid, Ripple }
        private static What KindOf(int f) => (f % 6) switch { 3 => What.Texels, 4 => What.Grid, 5 => What.Ripple, _ => What.Blocks };
        private static int SideOf(int f) => KindOf(f) == What.Blocks ? 16 << (f % 4) : 32;

        /// <summary>The next version of file <paramref name="f"/>: noise of its own in blocks, or one colour over a <c>.tga</c>.</summary>
        private void Rewrite(int f)
        {
            int side = SideOf(f), version = ++_now[f];
            byte[] file;
            if (KindOf(f) == What.Blocks)
            {
                file = new DecodeScript().Ms(894720068, side, side, Levels(side, side), Levels(side, side));
                for (int i = 128; i < file.Length; i++) file[i] ^= (byte)(version * 37 + f);
            }
            else
            {
                byte[] px = new byte[side * side * 4];
                Array.Fill(px, Colour(f, version));
                file = DecodeScript.TgaFile(2, side, side, 32, 8, px);
            }
            Array.Resize(ref _files[f], version + 1);
            _files[f][version] = file;
            _on.Put(Called(f), new OracleFile
            {
                Type = KindOf(f) == What.Blocks ? DdsResType : TgaResType, Bytes = file.Length, Side = side, Busy = 0,
                Txi = KindOf(f) switch { What.Grid => "proceduretype cycle\nnumx 2\nnumy 2\nfps 30\n", What.Ripple => "proceduretype arturo\ndistort 1\n", _ => null },
            });
        }

        private static byte Colour(int f, int version) => (byte)(60 + (f * 7 + version) % 190);

        /// <summary>A worker's read: a store that is locked at times, and the file as it is now.</summary>
        private string? Read(Job j)
        {
            OracleFile f = _on.Files[j.Resref];
            if (f.Busy > 0) { f.Busy--; j.Why = "the store was locked"; j.Retry = j.AutoRetry = true; Did("busy reads"); return null; }
            if (!j.TxiLoc.IsNull && f.Txi != null) ApplyWorkerTxiText(j, f.Txi);
            int of = int.Parse(j.Resref.AsSpan(6), System.Globalization.CultureInfo.InvariantCulture);
            Decode(j, _files[of][_now[of]]);
            Did(j.Tail ? "previews" : "decodes");
            return null;
        }

        // ---- the model ----

        /// <summary>Does the image hold a version of the file this reference may show?</summary>
        private bool Shows(Ref r, ScriptHeap.Image i)
        {
            What kind = KindOf(r.File);
            if (Array.IndexOf(i.Levels, null) >= 0) return false;
            if (kind is What.Grid or What.Ripple) return true;
            for (int v = _now[r.File]; v >= r.From; v--)
                if (kind == What.Texels ? OneColour(i.Levels, Colour(r.File, v)) : EndOf(_files[r.File][v], i.Levels)) return true;
            return false;
        }

        private static bool OneColour(byte[]?[] levels, byte colour) => Array.TrueForAll(levels, l => l.AsSpan().IndexOfAnyExcept(colour) < 0);

        /// <summary>Are these the last levels of the file's chain: all of them, or a preview's?</summary>
        private static bool EndOf(byte[] file, byte[]?[] levels)
        {
            ReadOnlySpan<byte> rest = file;
            for (int l = levels.Length - 1; l >= 0; l--)
            {
                if (!rest.EndsWith(levels[l])) return false;
                rest = rest[..^levels[l]!.Length];
            }
            return true;
        }

        private bool Fits(bool so, string what) { _check.Expect(so, what); return so; }

        private bool Look(string when)
        {
            foreach (Ref r in _held)
            {
                if (!Valid(r.Id)) return Wrong(r, when, "is dead while it is held");
                if (!TryDrawable(r.Id, out uint name, out _)) continue;
                uint image = VkTextures.ResidentImage(name).Value;
                if (image == 0) { Did("looks at one that waits"); continue; }
                if (!_heap.Images.TryGetValue(image, out ScriptHeap.Image? i)) return Wrong(r, when, $"draws image {image}, which is not on the device");
                if (!Shows(r, i)) return Wrong(r, when, $"shows none of versions {r.From} to {_now[r.File]}");
            }
            return true;
        }

        private bool Wrong(Ref r, string when, string what)
        {
            int i = r.Id.Index;
            return Fits(false, $"{when}: {Called(r.File)} in slot {OracleHost.Id(r.Id)}, {StateOf(r.Id)}, {what}");
        }

        // ---- the session ----

        internal string Run()
        {
            for (int round = 0; round < Rounds; round++)
            {
                // the first round is short of memory, the next of staging, and so on
                for (int step = 0; step < Steps; step++)
                {
                    Act();
                    if (Upto(3) != 0 && !Frame($"round {round} step {step}")) return Told();
                }
                if (!Calm(round)) return Told();
            }
            foreach (Ref r in _held) Release(r.Id);
            _held.Clear();
            Easy();
            EvictIdle();
            for (int n = 0; n < 4; n++) { _on.Work(); Drain(); Tick(); Ends(); }
            (long bytes, int kept) = VkTextures.ParkedForCheck();
            _check.Expect(_h->Live == 0 && _h->Graves == 0, $"{_h->Live} slots live and {_h->Graves} names to bury with nothing held");
            _check.Expect(_heap.Used == 0 && _heap.Images.Count == 0 && _heap.Seats == 0,
                          $"the device holds {_heap.Used} bytes in {_heap.Images.Count} images and {_heap.Seats} seats with nothing held");
            _check.Expect(_heap.Buffers == (_heap.SharesHost ? 1 : 0) && bytes == 0 && kept == 0, $"{_heap.Buffers} buffers, and {bytes} bytes kept under {kept} names with nothing held");
            _check.Expect(InFlight == 0 && _heap.Moving == 0 && VkTextures.MovingForCheck == 0,
                          $"{InFlight} textures on their way, {_heap.Moving} in transfer and {VkTextures.MovingForCheck} images to seat with nothing held");
            foreach (string must in (string[])["busy reads", "previews", "decodes", "looks at one that waits", "device losses", "module changes", "evictions", "transfers refused", "copies", "reloads", "forgotten"])
                _check.Expect(_did.ContainsKey(must), $"precondition: the session had {must}");
            return Told();
        }

        private string Told()
        {
            var all = new List<string>();
            foreach ((string what, long n) in _did) all.Add($"{n} {what}");
            return string.Join(", ", all);
        }

        private void Act()
        {
            int f = Upto(Names);
            switch (Upto(24))
            {
                case < 7:
                    if (_held.Count < 60) { TexId id = Acquire(Called(f), priority: Upto(3) != 0); if (!id.IsNull) _held.Add(new Ref { Id = id, File = f, From = _oldest[f] }); }
                    break;
                case < 12:
                    if (_held.Count == 0) break;
                    int k = Upto(_held.Count);
                    Release(_held[k].Id);
                    _held.RemoveAt(k);
                    break;
                case 12: Rewrite(f); _toReset.Add(f); QueueReset(Called(f)); Did("reloads"); break;
                case 13: if (Forget(Called(f))) Did("forgotten"); break;
                case 14: if (_vk.Residents!.Evict(1 + Upto(60_000))) Did("evictions"); break;
                case 15: _heap.RefuseUpload = Upto(3); _heap.RefuseCreate = Upto(2); break;
                case 16: _heap.RefuseSubmit = Upto(2); _heap.RefuseWait = Upto(2); _heap.RefuseRead = Upto(2); break;
                case 17: _heap.RefuseSend = 1; break;
                case 18: _heap.Size = 20_000 + Upto(160_000); _heap.HostLeft = Upto(4) == 0 ? 5000 : 1 << 30; VkTextures.CapReadbackForCheck(Upto(2) == 0 ? 5000 : long.MaxValue); _heap.Spills = Upto(4) == 0; break;
                case 19: if (_held.Count > 0) { RequestSampler(_held[Upto(_held.Count)].Id, Upto(2) == 0, Upto(2) == 0, null); } break;
                case 20: if (_held.Count > 0) PromoteUrgent(_held[Upto(_held.Count)].Id); break;
                case 21: if (_on.Files[Called(f)] is { Busy: 0 } file && !_held.Exists(r => r.File == f && !Resident(r.Id))) file.Busy = Upto(3); break;
                case 22: _on.Take(1 + Upto(4)); LightmapBake.Hold = Upto(6) == 0; break;
                default:
                    int rare = Upto(12);
                    if (rare == 0) Lose();
                    else if (rare == 1) ChangeModule();
                    else if (rare < 5) _on.Budget(1 + Upto(2));
                    break;
            }
        }

        private void Lose()
        {
            Did("device losses");
            ContextLost();
            Lend();
        }

        /// <summary>Every name is another file from here on. What is held keeps what it had, or loads what is there now.</summary>
        private void ChangeModule()
        {
            Did("module changes");
            for (int f = 0; f < Names; f++) { Rewrite(f); _oldest[f] = _now[f]; }
            _toReset.Clear();
            ModuleEdge();
        }

        private void Draw()
        {
            foreach (Ref r in _held)
                if (Upto(3) != 0 && TryDrawable(r.Id, out uint name, out _)) VkTextures.Index((int)name);
        }

        private void Ends() { _heap.Frame += Upto(8) == 0 ? VkBackend.MoveBackPeriod : 1; _vk.Residents!.FrameEnd(); }

        private bool Frame(string when)
        {
            _heap.StagingLeft = Upto(3) == 0 ? 3000 : 1 << 20;
            _heap.Finishes = Upto(2) == 0 ? Upto(3) : int.MaxValue;
            long copies = _h->SamplerDone;
            bool refuses = _heap.RefuseSend > 0;
            Draw();
            if (Upto(4) != 0) _on.Back(reversed: Upto(2) == 0);
            if (Upto(3) != 0) _on.Work(1 + Upto(6));
            _on.Clock.Step(Upto(400));
            Drain();
            if (refuses && _heap.RefuseSend == 0) Did("transfers refused");
            Tick();
            Applied();
            Ends();
            Did("copies", _h->SamplerDone - copies);
            return Look(when);
        }

        /// <summary>The tick resolved the names that were reset: a held one shows the new file or none.</summary>
        private void Applied()
        {
            foreach (int f in _toReset)
            {
                _oldest[f] = _now[f];
                foreach (Ref r in _held) if (r.File == f && !_detached[r.Id.Index]) r.From = _now[f];
            }
            _toReset.Clear();
        }

        /// <summary>The device has room for everything and refuses nothing.</summary>
        private void Easy()
        {
            (_heap.RefuseUpload, _heap.RefuseCreate, _heap.RefuseSubmit, _heap.RefuseWait, _heap.RefuseRead, _heap.RefuseSend) = (0, 0, 0, 0, 0, 0);
            (_heap.Size, _heap.HostLeft, _heap.StagingLeft, _heap.Spills) = (1 << 30, 1 << 30, 1 << 30, false);
            _heap.Finishes = int.MaxValue;
            VkTextures.CapReadbackForCheck(long.MaxValue);
            LightmapBake.Hold = false;
            _on.Back();
        }

        /// <summary>Nothing refuses any more, and a while goes by with all that is held drawn: all of it is there, and what is
        /// counted anywhere is what there is.</summary>
        private bool Calm(int round)
        {
            Easy();
            for (int n = 0; n < 24; n++)
            {
                _heap.StagingLeft = 1 << 30;
                _heap.Frame += VkBackend.MoveBackPeriod;
                _on.Clock.Step(1500);
                // a refused texture is asked for again by whoever wants it, as a recipe does
                foreach (Ref r in _held)
                {
                    if (StateOf(r.Id) == TexState.Failed) PromoteUrgent(r.Id);
                    if (TryDrawable(r.Id, out uint name, out _)) VkTextures.Index((int)name);
                }
                _on.Work(); Drain(); Tick(); Applied(); Ends();
            }
            string when = $"calm after round {round}";
            foreach (Ref r in _held)
            {
                if (!Resident(r.Id)) return Wrong(r, when, "is not here");
                if (!VkTextures.Resident(_name[r.Id.Index])) return Wrong(r, when, "waits for room there is");
            }
            if (!Look(when)) return false;
            int named = 0;
            long bytes = 0;
            for (int i = 1; i < _h->High; i++) if (_name[i] != 0) { named++; bytes += _bytes[i]; }
            var (kept, parked) = VkTextures.ParkedForCheck();
            // an idle texture put out for room waits until somebody draws it
            return Fits(_heap.Images.Count + parked == named && _heap.Seats == _heap.Images.Count,
                                 $"{when}: {named} textures with a name, {_heap.Images.Count} images, {parked} that wait, {_heap.Seats} seats")
                 & Fits(Held() == bytes, $"{when}: {Held()} bytes counted as held, {bytes} in the slots")
                 & Fits(InFlight == 0 && _heap.Moving == 0, $"{when}: {InFlight} textures on their way, {_heap.Moving} in transfer")
                 & Fits(_heap.Buffers == (_heap.SharesHost ? 1 : 0), $"{when}: {_heap.Buffers} readbacks")
                 & Fits(parked > 0 || kept == 0, $"{when}: {kept} bytes kept for nobody");
        }
    }
}
