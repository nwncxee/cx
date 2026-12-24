using System;
using System.Collections.Generic;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Every owned texture on the device: thin Vulkan API glue over the Rust-owned CPU residency,
/// reference-count, parked-entry, generation-clock, and cell-packer tables
/// (<c>cx_host::services::alloy::owned_textures</c>).
/// </summary>
internal static class VkTextures
{
    /// <summary>The first Vulkan-only name: far past any name GL hands out, so the two ranges never meet.</summary>
    internal const uint FirstName = 0x40000000;   // not-an-offset: a texture-name range

    /// <summary>One device's Vulkan API glue, replaced whole with the device (context loss drops both).</summary>
    private sealed class VkTexState : VkBackend.IResidents
    {
        public VkBackend? Dev;
        /// <summary>Labels already named in cx.log as refused for room: a repeat refusal adds no line.</summary>
        public readonly HashSet<string> Named = new();
        public readonly Dictionary<SamplerDesc, SamplerId> Samplers = new();
        /// <summary>System-RAM texels held ONLY while an entry is parked waiting for room.</summary>
        public readonly Dictionary<uint, byte[]?[]> ParkedTexels = new();
        public readonly Dictionary<uint, string> ParkedLabels = new();
        /// <summary>Reusable scratch buffers for zero-allocation eviction &amp; restore sweeps.</summary>
        public RustVkEvictCandidatePod[] EvictBuf = new RustVkEvictCandidatePod[64];
        public uint[] EvictGls = new uint[64];
        public RustVkTexEntryMetaPod[] RestoreBuf = new RustVkTexEntryMetaPod[64];
        /// <summary>An eviction's rows on their way through its readback, and each victim's levels as they fill.</summary>
        public readonly List<EvictPiece> Pieces = new();
        public readonly List<byte[]?[]> EvictTexels = new();
        /// <summary>An eviction is running.</summary>
        public bool Evicting;
        /// <summary>A device whose readbacks share the textures' heap: a <see cref="SpareReadback"/> held since it had room,
        /// for a heap so full that no readback fits; null on any other, whose readbacks sit in system RAM.</summary>
        public BufferId Spare;
        /// <summary>The most one readback asks for: no limit but in a golden.</summary>
        public long ReadbackMost = long.MaxValue;
        /// <summary>Every piece read back is refused: a golden's stand-in for a device that went away.</summary>
        public bool ReadsFail;
        /// <summary><see cref="Dev"/> is a check's, and <see cref="Device"/> answers it whatever the session draws with.</summary>
        public bool Lent;

        public bool Evict(long bytes) => EvictIdle(this, bytes);
        public void FrameEnd() => Restore(this);
    }

    /// <summary>Whole rows of one victim's level: their place in its bytes and in the readback.</summary>
    private readonly record struct EvictPiece(byte[] Level, long At, long From, int Bytes);

    private static VkTexState _s = new();

    /// <summary>The marker of the line that names a texture refused for room, with its size, the first time it is.</summary>
    internal const string WaitsForRoomTag = "[vram] texture waits for room";

    /// <summary>Distinct refusals logged before they are only counted.</summary>
    private const int RefusalLines = 8;

    private static Format FromVkFmt(byte code) => code switch
    {
        RustHost.P19TexVkFmtR8 => Format.R8,
        RustHost.P19TexVkFmtRg8 => Format.Rg8,
        RustHost.P19TexVkFmtRgba8 => Format.Rgba8,
        RustHost.P19TexVkFmtBc1 => Format.Bc1,
        RustHost.P19TexVkFmtBc1A => Format.Bc1A,
        RustHost.P19TexVkFmtBc2 => Format.Bc2,
        RustHost.P19TexVkFmtBc3 => Format.Bc3,
        RustHost.P19TexVkFmtBc4 => Format.Bc4,
        RustHost.P19TexVkFmtBc4S => Format.Bc4S,
        RustHost.P19TexVkFmtBc5 => Format.Bc5,
        RustHost.P19TexVkFmtBc5S => Format.Bc5S,
        RustHost.P19TexVkFmtBc6U => Format.Bc6U,
        RustHost.P19TexVkFmtBc6S => Format.Bc6S,
        RustHost.P19TexVkFmtBc7 => Format.Bc7,
        _ => Format.Unknown,
    };

    private static byte ToVkFmt(Format f) => f switch
    {
        Format.R8 => RustHost.P19TexVkFmtR8,
        Format.Rg8 => RustHost.P19TexVkFmtRg8,
        Format.Rgba8 => RustHost.P19TexVkFmtRgba8,
        Format.Bc1 => RustHost.P19TexVkFmtBc1,
        Format.Bc1A => RustHost.P19TexVkFmtBc1A,
        Format.Bc2 => RustHost.P19TexVkFmtBc2,
        Format.Bc3 => RustHost.P19TexVkFmtBc3,
        Format.Bc4 => RustHost.P19TexVkFmtBc4,
        Format.Bc4S => RustHost.P19TexVkFmtBc4S,
        Format.Bc5 => RustHost.P19TexVkFmtBc5,
        Format.Bc5S => RustHost.P19TexVkFmtBc5S,
        Format.Bc6U => RustHost.P19TexVkFmtBc6U,
        Format.Bc6S => RustHost.P19TexVkFmtBc6S,
        Format.Bc7 => RustHost.P19TexVkFmtBc7,
        _ => RustHost.P19TexVkFmtUnknown,
    };

    private static RustVkSamplerDescPod ToSamplerPod(in SamplerDesc s) => new()
    {
        Aniso = s.Aniso,
        Min = s.Min == Filter.Linear ? (byte)1 : (byte)0,
        Mag = s.Mag == Filter.Linear ? (byte)1 : (byte)0,
        Mip = s.Mip == MipMode.Linear ? (byte)2 : s.Mip == MipMode.Nearest ? (byte)1 : (byte)0,
        WrapS = s.Wrap == Wrap.Clamp ? (byte)1 : (byte)0,
        WrapT = s.WrapT == Wrap.Clamp ? (byte)1 : (byte)0,
    };

    private static SamplerDesc FromSamplerPod(in RustVkSamplerDescPod p) => new(
        p.Min != 0 ? Filter.Linear : Filter.Nearest,
        p.Mag != 0 ? Filter.Linear : Filter.Nearest,
        p.Mip == 2 ? MipMode.Linear : p.Mip == 1 ? MipMode.Nearest : MipMode.None,
        p.WrapS != 0 ? Wrap.Clamp : Wrap.Repeat,
        Aniso: p.Aniso,
        WrapT: p.WrapT != 0 ? Wrap.Clamp : Wrap.Repeat);

    private static RustVkTexEntryMetaPod MakeMeta(
        uint gl, uint imageId, uint handle, uint samplerId, long bytes, long drawn, long retryAt,
        Format f, int w, int h, int mips, bool grey, in SamplerDesc s)
    {
        RustVkSamplerDescPod sp = ToSamplerPod(in s);
        return new RustVkTexEntryMetaPod
        {
            Bytes = bytes, Drawn = drawn, RetryAt = retryAt,
            Gl = gl, ImageId = imageId, Handle = handle, SamplerId = samplerId,
            W = w, H = h, Mips = mips, Aniso = sp.Aniso,
            Fmt = ToVkFmt(f), Grey = grey ? (byte)1 : (byte)0, GenMips = 0, Wanted = 0,
            Min = sp.Min, Mag = sp.Mag, Mip = sp.Mip, WrapS = sp.WrapS, WrapT = sp.WrapT,
        };
    }

    private static ImageDesc DescOf(Format f, int w, int h, int mips, bool grey, string label)
        => new(ImageKind.Tex2D, f, w, h, 1, mips, 1, 1,
               ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc | (grey ? ImageUse.Grey : ImageUse.None), label);

    /// <summary>The device the mirror writes to, or null.</summary>
    internal static VkBackend? Device(ExtenderLog? log)
    {
        if (_s.Lent) return _s.Dev;
        if (!Renderer.OnVulkan || log == null || !OwnedTextures.Armed || AlloyGate.Failed) return null;
        if (AlloyDevice.Vulkan(log) is not VkBackend vk) return null;
        if (_s.Dev != vk) Attach(vk);
        return vk;
    }

    /// <summary>Why <see cref="Device"/> answers null.</summary>
    internal static string Absent(ExtenderLog? log)
        => !Renderer.OnVulkan ? "Alloy is not drawing on Vulkan"
         : log == null ? "the texture mirror has no log yet"
         : !OwnedTextures.Armed ? "Alloy does not own the textures"
         : AlloyGate.Failed ? "Alloy's gate failed"
         : AlloyDevice.Vulkan(log) is null ? "the Vulkan device does not exist"
         : "the device came back since it was asked for";

    /// <summary>A golden's device for the mirror, which it drops again with null.</summary>
    internal static void DeviceForCheck(VkBackend? vk) => Attach(vk);

    /// <summary><see cref="DeviceForCheck"/>, and <see cref="Device"/> answers it too until null is lent.</summary>
    internal static void LendForCheck(VkBackend? vk)
    {
        Attach(vk);
        _s.Lent = vk != null;
    }

    /// <summary>Bytes of texels kept in system memory for textures that wait for room, and how many names they are kept under.</summary>
    internal static (long Bytes, int Names) ParkedForCheck()
    {
        long bytes = 0;
        foreach (byte[]?[] levels in _s.ParkedTexels.Values)
            foreach (byte[]? l in levels) bytes += l?.LongLength ?? 0;
        return (bytes, _s.ParkedTexels.Count);
    }

    private static void Attach(VkBackend? vk)
    {
        if (_s.Dev?.Residents == _s) _s.Dev.Residents = null;
        if (!_s.Spare.IsNull) _s.Dev?.Destroy(_s.Spare);
        RustHost.P19TexVkAttachDevice();
        _s = new VkTexState { Dev = vk };
        if (vk == null) return;
        vk.Residents = _s;
        if (vk.HostSharesDevice) _s.Spare = vk.CreateReadback(SpareReadback, SpareReadback, "spare eviction readback", out _);
    }

    /// <summary>A new Vulkan image for owned name <paramref name="gl"/>, replacing whatever the name held.</summary>
    internal static ImageId Create(VkBackend vk, uint gl, Format f, int w, int h, int mips, bool grey, in SamplerDesc s, string label)
    {
        if (w <= 0 || h <= 0 || mips <= 0) { Refuse($"{label}: invalid dimensions {w}x{h} mips={mips}"); return default; }
        Forget(gl);
        VkTexState t = _s;
        ImageDesc desc = DescOf(f, w, h, mips, grey, label);
        long bytes = VkBackend.ImageBytes(desc);
        if (!t.Samplers.TryGetValue(s, out SamplerId samplerId)) t.Samplers[s] = samplerId = vk.CreateSampler(s);
        ImageId img = vk.CreateImage(desc);
        if (img.IsNull && vk.LastRefusalWasRoom)
        {
            TexRegistry.RefusedForRoom(bytes);
            t.ParkedTexels[gl] = new byte[mips][];
            t.ParkedLabels[gl] = label;
            RustVkTexEntryMetaPod meta = MakeMeta(gl, 0, 0, samplerId.Value, bytes, long.MinValue, vk.Frame + VkBackend.MoveBackPeriod, f, w, h, mips, grey, in s);
            RustHost.P19TexVkPark(in meta, countRefusal: true);
            if (t.Named.Add(label))
                vk.Log.Always($"VkTextures: {WaitsForRoomTag}: {label} needs {bytes / (1024.0 * 1024.0):0.#} MiB of device memory and none is free "
                                    + "-- it draws as the stand-in until there is room");
            return default;
        }
        if (img.IsNull) { Refuse($"{label}: the device refused a {f} {w}x{h} image"); return default; }
        BindlessHandle handle = vk.Bindless(img, samplerId);
        RustVkTexEntryMetaPod seated = MakeMeta(gl, img.Value, (uint)handle.Value, samplerId.Value, bytes, long.MinValue, 0, f, w, h, mips, grey, in s);
        RustHost.P19TexVkSeat(in seated, mutated: gl < FirstName, countMirrored: true);
        return img;
    }

    /// <summary>Begin an asynchronous transfer-queue texture creation for fresh streaming name <paramref name="gl"/>.</summary>
    internal static ImageId BeginAsync(VkBackend vk, uint gl, Format f, int w, int h, int mips, bool grey,
                                       in SamplerDesc s, string label, out SamplerId samplerId, out long bytes, out bool parked)
    {
        samplerId = default; bytes = 0; parked = false;
        if (w <= 0 || h <= 0 || mips <= 0) { Refuse($"{label}: invalid dimensions {w}x{h} mips={mips}"); return default; }
        Forget(gl);
        VkTexState t = _s;
        ImageDesc desc = DescOf(f, w, h, mips, grey, label);
        bytes = VkBackend.ImageBytes(desc);
        if (!t.Samplers.TryGetValue(s, out samplerId)) t.Samplers[s] = samplerId = vk.CreateSampler(s);
        ImageId img = vk.CreateImage(desc);
        if (img.IsNull && vk.LastRefusalWasRoom)
        {
            TexRegistry.RefusedForRoom(bytes);
            t.ParkedTexels[gl] = new byte[mips][];
            t.ParkedLabels[gl] = label;
            RustVkTexEntryMetaPod meta = MakeMeta(gl, 0, 0, samplerId.Value, bytes, long.MinValue, vk.Frame + VkBackend.MoveBackPeriod, f, w, h, mips, grey, in s);
            RustHost.P19TexVkPark(in meta, countRefusal: true);
            parked = true;
            if (t.Named.Add(label))
                vk.Log.Always($"VkTextures: {WaitsForRoomTag}: {label} needs {bytes / (1024.0 * 1024.0):0.#} MiB of device memory and none is free "
                                    + "-- it draws as the stand-in until there is room");
            return default;
        }
        if (img.IsNull) { Refuse($"{label}: the device refused a {f} {w}x{h} image"); return default; }
        return img;
    }

    /// <summary>Seat a previously <see cref="BeginAsync"/>'d image into the mirror and mint its bindless index.</summary>
    internal static bool CompleteAsync(VkBackend vk, uint gl, ImageId img, SamplerId samplerId, Format f, int w, int h,
                                       int mips, bool grey, in SamplerDesc s, string label, long bytes)
    {
        if (_s.Dev != vk) return false;
        Forget(gl);
        BindlessHandle handle = vk.Bindless(img, samplerId);
        RustVkTexEntryMetaPod seated = MakeMeta(gl, img.Value, (uint)handle.Value, samplerId.Value, bytes, long.MinValue, 0, f, w, h, mips, grey, in s);
        RustHost.P19TexVkSeat(in seated, mutated: gl < FirstName, countMirrored: true);
        return true;
    }

    /// <summary>Level <paramref name="level"/> of <paramref name="gl"/>'s texels: onto its image, or kept for when it has room.</summary>
    internal static bool Upload(VkBackend vk, uint gl, int level, ReadOnlySpan<byte> bytes)
    {
        if (!RustHost.P19TexVkGetMeta(gl, out RustVkTexEntryMetaPod m) || (uint)level >= (uint)m.Mips) return false;
        if (m.ImageId != 0) return vk.Upload(new ImageId(m.ImageId), level, 0, bytes);
        if (_s.ParkedTexels.TryGetValue(gl, out byte[]?[]? texels) && (uint)level < (uint)texels.Length)
        {
            texels[level] = bytes.ToArray();
            return true;
        }
        return false;
    }

    /// <summary>Fill <paramref name="gl"/>'s levels below the first from it, now or once it has room.</summary>
    internal static void GenerateMips(VkBackend vk, uint gl)
    {
        if (!RustHost.P19TexVkSetGenMipsParked(gl, out uint imageId)) return;
        if (imageId != 0) vk.GenerateMips(new ImageId(imageId));
    }

    /// <summary>The least an eviction's readback shrinks to when no larger one has room: small enough for a gap a full
    /// heap leaves, and a row of the widest texture if that is more.</summary>
    private const long LeastReadback = 64 << 10;

    /// <summary>Bytes of the readback a device whose readbacks share the textures' heap keeps for evictions: room for a row of any texture.</summary>
    private const long SpareReadback = 1 << 20;

    /// <summary>Free about <paramref name="bytes"/> of idle mirrors, least recently drawn first. Victim selection
    /// runs in a single O(N + M log M) pass inside Rust with zero managed closure allocations. Refused inside
    /// itself: what an eviction creates on its way may find no room either.</summary>
    private static bool EvictIdle(VkTexState t, long bytes)
    {
        if (t.Dev is not VkBackend vk || t.Evicting) return false;
        t.Evicting = true;
        try
        {
            AlloyRenderer.HoldRecordTextures();
            EmitterSim.HoldTextures();
            Db.ContentTable.HoldTextures();
            int n = RustHost.P19TexVkSelectEvict(bytes, vk.Frame - 1);
            if (n <= 0) return false;
            if (t.EvictBuf.Length < n) t.EvictBuf = new RustVkEvictCandidatePod[n];
            if (t.EvictGls.Length < n) t.EvictGls = new uint[n];
            int got = RustHost.P19TexVkCopyEvictCandidates(t.EvictBuf.AsSpan(0, n));
            return got > 0 && ReadOut(t, vk, got);
        }
        finally { t.Evicting = false; }
    }

    /// <summary>The first <paramref name="n"/> victims of <c>EvictBuf</c> read into system memory and freed: in one submit
    /// when a readback for all of them has room, else a piece at a time through the largest that has or the spare, each texture
    /// freed as its last piece lands. True when any was freed.</summary>
    private static bool ReadOut(VkTexState t, VkBackend vk, int n)
    {
        long all = 0, row = 0;
        for (int i = 0; i < n; i++)
        {
            ref readonly RustVkEvictCandidatePod c = ref t.EvictBuf[i];
            ImageDesc d = DescOf(FromVkFmt(c.Fmt), c.W, c.H, c.Mips, c.Grey != 0, "");
            for (int l = 0; l < c.Mips; l++)
            {
                all += Aligned(VkBackend.LevelBytes(d, l));
                row = Math.Max(row, VkBackend.LevelBytes(d, l) / BlockRows(d, l));
            }
        }
        if (all <= 0) return false;
        BufferId rb = vk.CreateReadback(Math.Min(all, t.ReadbackMost), Math.Max(LeastReadback, row), "evicted textures", out long room);
        bool spare = rb.IsNull && row <= SpareReadback;
        if (spare) (rb, room) = (t.Spare, SpareReadback);
        if (rb.IsNull) return false;
        var cl = new CommandList("evict textures", 1 << 12, vk.Log);
        t.Pieces.Clear();
        t.EvictTexels.Clear();
        int freed = 0;
        long used = 0;
        bool ok = true;
        for (int i = 0; ok && i < n; i++)
        {
            RustVkEvictCandidatePod c = t.EvictBuf[i];
            ImageDesc d = DescOf(FromVkFmt(c.Fmt), c.W, c.H, c.Mips, c.Grey != 0, "");
            var texels = new byte[c.Mips][];
            t.EvictTexels.Add(texels);
            for (int l = 0; ok && l < c.Mips; l++)
            {
                long level = VkBackend.LevelBytes(d, l);
                int rows = BlockRows(d, l), w = Math.Max(1, c.W >> l), h = Math.Max(1, c.H >> l);
                int tall = d.Fmt.IsCompressed() ? 4 : 1;
                long pitch = level / rows;
                texels[l] = new byte[level];
                for (int y = 0; y < rows;)
                {
                    int take = VkBackend.ReadbackRows(pitch, rows - y, room - used);
                    if (take <= 0)
                    {
                        ok = used > 0 && Land(t, vk, cl, rb, i, ref freed);
                        if (!ok) break;
                        used = 0;
                        continue;
                    }
                    cl.CopyImageToBuffer(new CopyToBufferCmd(new ImageId(c.ImageId), new ImageRegion(l, 0, y * tall, 0),
                                                             w, Math.Min(take * tall, h - y * tall), rb, used));
                    t.Pieces.Add(new EvictPiece(texels[l], y * pitch, used, (int)(take * pitch)));
                    used += Aligned(take * pitch);
                    y += take;
                }
            }
        }
        if (ok) Land(t, vk, cl, rb, n, ref freed);
        if (!spare) vk.Destroy(rb);
        t.Pieces.Clear();
        t.EvictTexels.Clear();
        if (freed > 0) RustHost.P19TexVkCommitEvict(t.EvictGls.AsSpan(0, freed), vk.Frame);
        return freed > 0;
    }

    /// <summary>Submit the pieces recorded so far, wait, copy them out, and free the victims before
    /// <paramref name="whole"/>, whose every piece has landed. False when the device refused: nothing more is freed.</summary>
    private static bool Land(VkTexState t, VkBackend vk, CommandList cl, BufferId rb, int whole, ref int freed)
    {
        if (!vk.Submit(cl) || !vk.WaitSubmitted()) return false;
        foreach (EvictPiece p in t.Pieces)
            if (!Read(t, vk, rb, in p)) return false;
        t.Pieces.Clear();
        cl.Reset();
        for (; freed < whole; freed++)
        {
            ref readonly RustVkEvictCandidatePod c = ref t.EvictBuf[freed];
            t.EvictGls[freed] = c.Gl;
            vk.DestroyNow(new ImageId(c.ImageId), new BindlessHandle(c.Handle));
            t.ParkedTexels[c.Gl] = t.EvictTexels[freed];
            t.ParkedLabels[c.Gl] = $"owned {c.Gl}";
        }
        return true;
    }

    /// <summary>One landed piece out of the readback into its level.</summary>
    private static bool Read(VkTexState t, VkBackend vk, BufferId rb, in EvictPiece p)
        => !t.ReadsFail && vk.ReadMapped(rb, p.From, p.Level.AsSpan((int)p.At, p.Bytes));

    /// <summary>Rows of texels level <paramref name="level"/> of <paramref name="d"/> holds, or of blocks for a compressed one.</summary>
    private static int BlockRows(in ImageDesc d, int level)
    {
        int h = Math.Max(1, d.H >> level);
        return d.Fmt.IsCompressed() ? (h + 3) / 4 : h;
    }

    /// <summary>The golden's hold on the readback's size, so the pieces run on a card whose system RAM always has room.</summary>
    internal static void CapReadbackForCheck(long most) => _s.ReadbackMost = most;

    /// <inheritdoc cref="VkTexState.ReadsFail"/>
    internal static void FailReadsForCheck(bool fail) => _s.ReadsFail = fail;

    private static long Aligned(long n) => RustHost.P19TexVkAlignLevel(n);

    /// <summary>The frame's end: each waiting name a draw asked for, whose retry is due, goes back on the device.</summary>
    private static void Restore(VkTexState t)
    {
        int parkedN = RustHost.P19TexVkParkedLen();
        if (parkedN == 0 || t.Dev is not VkBackend vk) return;
        if (t.RestoreBuf.Length < parkedN) t.RestoreBuf = new RustVkTexEntryMetaPod[parkedN];
        long frame = vk.Frame;
        int dueN = RustHost.P19TexVkCopyDueRestores(frame, t.RestoreBuf.AsSpan(0, parkedN));
        if (dueN == 0) return;

        bool seated = false;
        for (int i = 0; i < dueN; i++)
        {
            ref readonly RustVkTexEntryMetaPod m = ref t.RestoreBuf[i];
            if (!t.ParkedTexels.TryGetValue(m.Gl, out byte[]?[]? texels) || texels == null)
            {
                RustHost.P19TexVkDeferRestore(m.Gl, frame + VkBackend.MoveBackPeriod);
                continue;
            }
            string label = t.ParkedLabels.TryGetValue(m.Gl, out string? lbl) ? lbl : $"owned {m.Gl}";
            ImageId img = vk.CreateImage(DescOf(FromVkFmt(m.Fmt), m.W, m.H, m.Mips, m.Grey != 0, label));
            if (img.IsNull || !UploadAll(vk, img, texels))
            {
                if (!img.IsNull) vk.Destroy(img);
                RustHost.P19TexVkDeferRestore(m.Gl, frame + VkBackend.MoveBackPeriod);
                continue;
            }
            BindlessHandle handle = vk.Bindless(img, new SamplerId(m.SamplerId));
            RustHost.P19TexVkCommitRestore(m.Gl, img.Value, (uint)handle.Value, frame);
            if (m.GenMips != 0) vk.GenerateMips(img);
            t.ParkedTexels.Remove(m.Gl);
            t.ParkedLabels.Remove(m.Gl);
            seated = true;
        }
        if (seated) AlloyRenderer.InvalidateRecords(RecordWhole.Handles);
    }

    private static bool UploadAll(VkBackend vk, ImageId img, byte[]?[] texels)
    {
        for (int l = 0; l < texels.Length; l++)
            if (texels[l] is byte[] b && !vk.Upload(img, l, 0, b)) return false;
        return true;
    }

    /// <summary><paramref name="gl"/> is a copy of <paramref name="src"/>'s texels under sampler <paramref name="s"/>.</summary>
    internal static bool Clone(uint src, uint gl, in SamplerDesc s)
    {
        VkTexState t = _s;
        if (t.Dev == null || !RustHost.P19TexVkGetMeta(src, out RustVkTexEntryMetaPod srcMeta)) return false;
        if (srcMeta.ImageId == 0)
        {
            RustHost.P19TexVkMarkDrawn(src, hasDev: false, frame: 0, out _, out _);
            return false;
        }
        if (!t.Samplers.TryGetValue(s, out SamplerId sid)) t.Samplers[s] = sid = t.Dev.CreateSampler(s);
        BindlessHandle handle = t.Dev.Bindless(new ImageId(srcMeta.ImageId), sid);
        RustVkSamplerDescPod sp = ToSamplerPod(in s);
        if (!RustHost.P19TexVkCloneEntry(src, gl, (uint)handle.Value, sid.Value, in sp, out uint oldHandle, out uint oldImg))
        {
            t.Dev.Unbind(handle);
            return false;
        }
        t.ParkedTexels.Remove(gl);
        t.ParkedLabels.Remove(gl);
        if (oldHandle != 0) t.Dev.Unbind(new BindlessHandle(oldHandle));
        if (oldImg != 0) t.Dev.Destroy(new ImageId(oldImg));
        return true;
    }

    /// <summary>Output bytes per texel and Vulkan format for <see cref="Pack"/> / <see cref="PackInto"/>.</summary>
    internal static int PackStride(int channels, bool nibbles, out Format f)
    {
        int outPx = RustHost.P19TexVkPackStride(channels, nibbles, out byte vkFmt);
        f = FromVkFmt(vkFmt);
        return outPx;
    }

    /// <summary>One cell of an uncompressed sheet, tightly packed into caller-provided <paramref name="dst"/>.
    /// Allocates nothing; bounds-verified by Rust.</summary>
    internal static void PackInto(ReadOnlySpan<byte> src, int rowPixels, int x0, int y0, int w, int h, int channels, bool nibbles, Span<byte> dst, out Format f)
    {
        byte vkFmt = RustHost.P19TexVkPackCell(src, rowPixels, x0, y0, w, h, channels, nibbles, dst);
        if (vkFmt == RustHost.P19TexVkFmtUnknown)
            PackStride(channels, nibbles, out f);
        else
            f = FromVkFmt(vkFmt);
    }

    /// <summary>One cell of an uncompressed sheet, tightly packed for Vulkan; null sheet packs zeros.</summary>
    internal static unsafe byte[] Pack(byte* sheet, int rowPixels, int x0, int y0, int w, int h, int channels, bool nibbles, out Format f)
    {
        RustPackCheckOut chk = RustHost.P19TexVkValidatePack(
            rowPixels, x0, y0, w, h, channels, nibbles, hasSrc: false, srcLen: 0, dstLen: int.MaxValue);
        f = FromVkFmt(chk.VkFmt);
        if (chk.Ok == 0) return Array.Empty<byte>();
        byte[] px = new byte[chk.DstBytes];
        if (sheet == null) return px;
        var src = new ReadOnlySpan<byte>(sheet, chk.SrcMinBytes);
        PackInto(src, rowPixels, x0, y0, w, h, channels, nibbles, px, out f);
        return px;
    }

    /// <summary>A name for a texture that lives on Vulkan only.</summary>
    internal static uint NewName() => RustHost.P19TexVkAllocName();

    /// <summary>Does <paramref name="gl"/> hold an image?</summary>
    internal static bool Has(uint gl) => RustHost.P19TexVkHas(gl);

    /// <summary>Owned name <paramref name="gl"/>'s image is on the device now, not waiting for room.</summary>
    internal static bool Resident(uint gl) => RustHost.P19TexVkResident(gl);

    /// <summary>The bytes <paramref name="gl"/>'s image holds over every level; 0 when it has none.</summary>
    internal static long Bytes(uint gl) => RustHost.P19TexVkBytes(gl);

    /// <summary>The sampler <paramref name="gl"/>'s mirror was made with.</summary>
    internal static SamplerDesc? SamplerOf(uint gl)
    {
        if (!RustHost.P19TexVkGetMeta(gl, out RustVkTexEntryMetaPod m)) return null;
        return FromSamplerPod(new RustVkSamplerDescPod
        {
            Aniso = m.Aniso, Min = m.Min, Mag = m.Mag, Mip = m.Mip, WrapS = m.WrapS, WrapT = m.WrapT,
        });
    }

    /// <summary>A live record holds owned name <paramref name="gl"/>: marked drawn this frame.</summary>
    internal static void Held(uint gl)
    {
        if (_s.Dev is VkBackend vk) RustHost.P19TexVkMarkHeld(gl, vk.Frame);
    }

    /// <summary>The bindless index of <paramref name="gl"/>'s mirror; 0 when it has none or waits for room.</summary>
    internal static uint Index(int gl)
    {
        VkBackend? dev = _s.Dev;
        return RustHost.P19TexVkMarkDrawn((uint)gl, dev != null, dev?.Frame ?? 0, out _, out uint handle) ? handle : 0;
    }

    /// <summary>The mirror's image, for a bound (not bindless) read; null id when it has none or waits for room.</summary>
    internal static ImageId Image(int gl)
    {
        VkBackend? dev = _s.Dev;
        return RustHost.P19TexVkMarkDrawn((uint)gl, dev != null, dev?.Frame ?? 0, out uint imageId, out _) ? new ImageId(imageId) : default;
    }

    /// <summary>The mirror's currently seated image without marking it drawn or requesting restore when parked.</summary>
    internal static ImageId ResidentImage(uint gl) => new(RustHost.P19TexVkResidentImage(gl));

    /// <summary>Off-device self-check: register a parked mirror entry with <c>Wanted == false</c>.</summary>
    internal static void ParkForCheck(uint gl) => RustHost.P19TexVkParkSynthetic(gl);

    /// <summary>Off-device self-check: whether <paramref name="gl"/>'s mirror entry has been marked wanted for restore.</summary>
    internal static bool IsWantedForCheck(uint gl) => RustHost.P19TexVkIsWanted(gl);

    /// <summary>Off-device self-check: remove a synthetic entry added by <see cref="ParkForCheck"/>.</summary>
    internal static void UnparkForCheck(uint gl) => RustHost.P19TexVkUnparkSynthetic(gl);

    /// <summary>The sampler a bound read of <paramref name="gl"/>'s mirror goes through; null id when it has none.</summary>
    internal static SamplerId SamplerId(int gl) => new(RustHost.P19TexVkSamplerIdOf((uint)gl));

    /// <summary>The handle the record tables carry for owned name <paramref name="gl"/> on Vulkan.</summary>
    internal static ulong HandleOf(uint gl) => RustHost.P19TexVkHandleOf(gl);

    /// <summary>The mirror's generation: unchanged means every handle resolves to the index it did.</summary>
    internal static long Generation => RustHost.P19TexVkStatsSnap().Gen;

    /// <summary>Mutation generation: unchanged means no existing mirrored handle changed.</summary>
    internal static long MutateGen => RustHost.P19TexVkStatsSnap().MutateGen;

    /// <summary>World-only mutation generation: unchanged means no world texture name mutated.</summary>
    internal static long WorldMutateGen => RustHost.P19TexVkStatsSnap().WorldMutateGen;

    /// <summary>The bindless index of the mirror behind <see cref="HandleOf"/>'s <paramref name="handle"/>; 0 when none.</summary>
    internal static uint IndexOfHandle(ulong handle)
    {
        uint gl = RustHost.P19TexVkGlOfHandle(handle);
        return gl != 0 ? Index((int)gl) : 0;
    }

    /// <summary>The GL name died: its mirror and its index go after the frames in flight.</summary>
    internal static void Forget(uint gl)
    {
        VkTexState s = _s;
        if (s.Dev == null) return;
        if (!RustHost.P19TexVkForget(gl, out uint unbindHandle, out uint destroyImg)) return;
        s.ParkedTexels.Remove(gl);
        s.ParkedLabels.Remove(gl);
        if (unbindHandle != 0) s.Dev.Unbind(new BindlessHandle(unbindHandle));
        if (destroyImg != 0) s.Dev.Destroy(new ImageId(destroyImg));
    }

    /// <summary>A texture whose mirror could not be made draws with the null index; logged a few times, then counted.</summary>
    internal static void Refuse(string why)
    {
        long refused = RustHost.P19TexVkNoteRefusal();
        if (refused <= RefusalLines)
            KnobGroup.Log?.Always($"VkTextures: REFUSED {why} -- the texture draws as the stand-in on Vulkan"
                                + (refused == RefusalLines ? "; further refusals are only counted" : ""));
    }

    /// <summary>The engine's sampler state (GL enums) translated via Rust.</summary>
    internal static SamplerDesc Sampler(int min, int mag, int wrapS, int wrapT, float aniso)
    {
        RustVkSamplerDescPod p = RustHost.P19TexVkTranslateSampler(min, mag, wrapS, wrapT, aniso);
        return FromSamplerPod(in p);
    }

    /// <summary>The seam's twin of a GL compressed internal format via Verus-verified Rust.</summary>
    internal static Format Compressed(uint gl) => FromVkFmt(RustHost.P19TexVkCompressedFormat(gl));

    /// <summary>The textures refused for room that wait to be placed again.</summary>
    internal static int Waiting => RustHost.P19TexVkParkedLen();

    /// <summary>Oracle: the GL tokens glcorearb.h assigns, hand-written, against the seam formats they are.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VkTextures.SelfCheck");
        check.Expect(Compressed(0x83F0) == Format.Bc1 && Compressed(0x83F3) == Format.Bc3 && Compressed(0x8DBD) == Format.Bc5   // not-an-offset: GL compressed format tokens
                  && Compressed(0x8E8C) == Format.Bc7 && Compressed(0x9274) == Format.Unknown,   // not-an-offset: GL compressed format tokens
            "DXT1 0x83F0 is BC1, DXT5 0x83F3 BC3, RG_RGTC2 0x8DBD BC5, RGBA_BPTC 0x8E8C BC7; ETC2 0x9274 has no Vulkan twin");
        SamplerDesc s = Sampler(0x2703, 0x2601, 0x812F, 0x2901, aniso: 1f);   // not-an-offset: GL sampler tokens
        check.Expect(s.Min == Filter.Linear && s.Mip == MipMode.Linear && s.Mag == Filter.Linear && s.Wrap == Wrap.Clamp && s.WrapT == Wrap.Repeat,
            "LINEAR_MIPMAP_LINEAR 0x2703 / LINEAR 0x2601 / CLAMP_TO_EDGE 0x812F on S / REPEAT 0x2901 on T read as trilinear, clamped on S only");
        check.Expect(Sampler(0x2700, 0x2600, 0x2901, 0x2901, 1f).Mip == MipMode.Nearest && Sampler(0x2600, 0x2600, 0x2901, 0x2901, 1f).Mip == MipMode.None,   // not-an-offset: GL sampler tokens
            "NEAREST_MIPMAP_NEAREST 0x2700 picks the nearest mip; plain NEAREST 0x2600 reads the base level only");
        check.Expect(Post.Aniso.Default == 16 && string.Join(' ', Post.Aniso.Values) == "1 2 4 8 16",
            $"post.aniso offers 1, 2, 4, 8 and 16 and defaults to 16x, so today's image is unchanged (offers: {string.Join(' ', Post.Aniso.Values)}, default {Post.Aniso.Default}x)");
        check.Expect(Math.Abs(Sampler(0x2703, 0x2601, 0x2901, 0x2901, aniso: 4f).Aniso - 4f) < 1e-6f   // not-an-offset: GL sampler tokens
                  && Math.Abs(s.Aniso - 1f) < 1e-6f,
            "the sampler asks for the level its caller named -- four samples for 4, and one where the caller takes no anisotropy");
        check.Expect(!Clone(0x7FFFFFFEu, 0x7FFFFFFFu, s) && !Has(0x7FFFFFFFu),   // not-an-offset: synthetic GL texture names for self-check
            "cloning a missing or unseated source returns false and registers no broken target");

        const uint parkedGl = 0x7FFFFFFDu, seatedGl = 0x7FFFFFFCu, missingGl = 0x7FFFFFFBu;   // not-an-offset: synthetic GL texture names for self-check
        RustHost.P19TexVkParkSynthetic(parkedGl);
        RustHost.P19TexVkSeatSynthetic(seatedGl, 7);
        try
        {
            check.Expect(ResidentImage(missingGl).IsNull, "ResidentImage of an unknown name returns null");
            RustHost.P19TexVkGetMeta(parkedGl, out RustVkTexEntryMetaPod pm);
            RustHost.P19TexVkGetMeta(seatedGl, out RustVkTexEntryMetaPod sm);
            check.Expect(ResidentImage(parkedGl).IsNull && !IsWantedForCheck(parkedGl) && pm.Drawn == long.MinValue,
                "ResidentImage on a parked entry returns null without marking it wanted or drawn");
            check.Expect(ResidentImage(seatedGl) == new ImageId(7) && !IsWantedForCheck(seatedGl) && sm.Drawn == long.MinValue,
                "ResidentImage on a seated entry returns its ImageId without mutating Drawn or Wanted");
        }
        finally
        {
            RustHost.P19TexVkUnparkSynthetic(parkedGl);
            RustHost.P19TexVkUnparkSynthetic(seatedGl);
        }

        byte[] rgbSheet = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
        byte[] cellDst = new byte[4];
        PackInto(rgbSheet, rowPixels: 2, x0: 1, y0: 1, w: 1, h: 1, channels: 3, nibbles: false, cellDst, out Format packFmt);
        AllocMark packMark = AllocMark.Start();
        PackInto(rgbSheet, rowPixels: 2, x0: 1, y0: 1, w: 1, h: 1, channels: 3, nibbles: false, cellDst, out packFmt);
        long packAlloc = packMark.Delta();
        check.Expect(packFmt == Format.Rgba8 && cellDst[0] == 100 && cellDst[1] == 110 && cellDst[2] == 120 && cellDst[3] == 255 && packAlloc == 0,
            $"PackInto wrote ({cellDst[0]},{cellDst[1]},{cellDst[2]},{cellDst[3]}) fmt {packFmt} alloc {packAlloc} B, expected (100,110,120,255) Rgba8 0 B");

        log.Info(check.Ok ? "VkTextures.SelfCheck: passed" : "VkTextures.SelfCheck: FAILED");
        return check.Ok;
    }
}
