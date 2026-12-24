using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What the owned textures do on the device, asked of Rust (<c>cx_alloy::tex_device</c>), and what Rust asks back
/// on the way: with none of its locks held, on this thread, before the call returns.</summary>
internal static unsafe partial class VkTextures
{
    /// <summary>Mirrors <c>HostCalls</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct HostCalls
    {
        public delegate* unmanaged[Cdecl]<void> Hold, Seated;
        public delegate* unmanaged[Cdecl]<long, void> RefusedForRoom;
        public delegate* unmanaged[Cdecl]<byte*, nuint, byte> MaySubmit;
        public delegate* unmanaged[Cdecl]<void> Landed;
        public delegate* unmanaged[Cdecl]<byte*, nuint, byte, void> Say;
    }

    /// <summary>Mirrors <c>OnDevice</c>: a real device by its handle, a check's by the calls it answers.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct OnDevice
    {
        public IntPtr Dev;
        public VkBackend.LentCalls* Lent;
        public nint At;
        public HostCalls* Host;
    }

    /// <summary>Mirrors <c>AskView</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct AskView
    {
        public VkNative.SamplerDescFfi Sampler;
        public uint Gl;
        public int W, H, Mips;
        public byte Fmt, Grey, Pad0, Pad1;
    }

    /// <summary>Mirrors <c>Made</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Made
    {
        public uint Image, Sampler;
        public long Bytes;
        public byte Parked;
        private fixed byte _pad[7];
    }

    /// <summary>Mirrors <c>JobView</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct JobView
    {
        public TexRegistry.UploadPicture Picture;
        public byte* Texels, Label;
        public nuint LabelLen;
        public VkNative.SamplerDescFfi Sampler;
        public uint Gl;
    }

    /// <summary>Mirrors <c>Moved</c>: the cells and warps a step showed, and whether the device would not take one.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Moved { public int Cells, Warps, Refused; }

    /// <summary>What became of a picture, as the <c>cxrs_tex_device_put*</c> answer it.</summary>
    internal enum Went : byte
    {
        /// <summary>On the device, or in memory until there is room.</summary>
        Up,
        NoFormat, Short, Refused, Level, Moving, NoStaging,
    }

    [DllImport("cxrs")] private static extern void cxrs_tex_device_attach(OnDevice* old, OnDevice* now);
    [DllImport("cxrs")] private static extern uint cxrs_tex_device_create(OnDevice* on, AskView* ask, byte* label, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_begin(OnDevice* on, AskView* ask, byte* label, nuint len, Made* made);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_seat(OnDevice* on, AskView* ask, byte* label, nuint len, Made* made);
    [DllImport("cxrs")] private static extern byte cxrs_tex_device_upload(OnDevice* on, uint gl, int level, byte* bytes, nuint len);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_generate_mips(OnDevice* on, uint gl);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_forget(OnDevice* on, uint gl);
    [DllImport("cxrs")] private static extern byte cxrs_tex_device_clone(OnDevice* on, uint src, uint gl, VkNative.SamplerDescFfi* sampler);
    [DllImport("cxrs")] private static extern byte cxrs_tex_device_evict(OnDevice* on, long bytes);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_frame_end(OnDevice* on);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_refuse(OnDevice* on, byte* why, nuint len);
    [DllImport("cxrs")] private static extern Went cxrs_tex_device_put(OnDevice* on, JobView* job, int* level);
    [DllImport("cxrs")] private static extern Went cxrs_tex_device_put_later(OnDevice* on, JobView* job, uint tag, int* level);
    [DllImport("cxrs")] private static extern byte cxrs_tex_device_complete(OnDevice* on, uint tag);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_abandon(OnDevice* on, uint tag);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_drop_moving();
    [DllImport("cxrs")] private static extern nuint cxrs_tex_device_moving();
    [DllImport("cxrs")] private static extern byte cxrs_tex_device_has_staging(OnDevice* on, long bytes);
    [DllImport("cxrs")] private static extern nuint cxrs_tex_device_send(OnDevice* on, uint* refused, nuint cap);
    [DllImport("cxrs")] private static extern nuint cxrs_tex_device_poll(OnDevice* on, uint* done, nuint cap);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_step(OnDevice* on, float cycles, float ripples, Moved* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_show(OnDevice* on, uint gl, nint sheet, int frame, nint ripple, Moved* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_palette_send(OnDevice* on, PltPalettes.VkCopy* copy, byte* label, nuint len, byte* rgba, nuint bytes, long sends);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_cap_readback(long most);
    [DllImport("cxrs")] private static extern void cxrs_tex_device_fail_reads(byte fail);
    [DllImport("cxrs")] private static extern nuint cxrs_tex_device_abi_size(uint which);

    private static readonly HostCalls* _host = MakeHost();
    /// <summary>What a call back from Rust threw: thrown on once Rust has returned.</summary>
    private sealed class ThrownState { public ExceptionDispatchInfo? First; }
    private static readonly ThrownState _thrown = new();

    private static HostCalls* MakeHost()
    {
        var h = (HostCalls*)NativeMemory.Alloc((nuint)sizeof(HostCalls));
        *h = new HostCalls
        {
            Hold = &OnHold, Seated = &OnSeated, RefusedForRoom = &OnRefusedForRoom, MaySubmit = &OnMaySubmit, Landed = &OnLanded, Say = &OnSay,
        };
        return h;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnHold()
    {
        try
        {
            AlloyRenderer.HoldRecordTextures();
            EmitterSim.HoldTextures();
            ContentTable.HoldTextures();
        }
        catch (Exception e) { Threw(e); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnSeated()
    {
        try { AlloyRenderer.InvalidateRecords(RecordWhole.Handles); }
        catch (Exception e) { Threw(e); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRefusedForRoom(long bytes)
    {
        try { TexRegistry.RefusedForRoom(bytes); }
        catch (Exception e) { Threw(e); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnMaySubmit(byte* list, nuint len)
    {
        try { return _s.Dev is VkBackend vk && vk.MaySubmit(Encoding.UTF8.GetString(list, (int)len)) ? (byte)1 : (byte)0; }
        catch (Exception e) { Threw(e); return 0; }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnLanded()
    {
        try { _s.Dev?.Landed(); }
        catch (Exception e) { Threw(e); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnSay(byte* line, nuint len, byte refused)
    {
        try
        {
            string said = Encoding.UTF8.GetString(line, (int)len);
            if (refused != 0) KnobGroup.Log?.Always(said); else _s.Dev?.Log.Always(said);
        }
        catch (Exception e) { Threw(e); }
    }

    private static void Threw(Exception e) => _thrown.First ??= ExceptionDispatchInfo.Capture(e);

    private static void Rethrow()
    {
        if (_thrown.First is not { } e) return;
        _thrown.First = null;
        e.Throw();
    }

    private static OnDevice On(VkBackend? vk) => new() { Dev = vk?.Handle ?? 0, Lent = vk == null ? null : vk.Lent, At = vk?.LentAt ?? 0, Host = _host };

    private static AskView Asked(uint gl, Format f, int w, int h, int mips, bool grey, in SamplerDesc s)
        => new() { Sampler = VkBackend.Ffi(in s), Gl = gl, W = w, H = h, Mips = mips, Fmt = (byte)f, Grey = grey ? (byte)1 : (byte)0 };

    private static void AttachRust(VkBackend? was, VkBackend? now)
    {
        OnDevice o = On(was), n = On(now);
        cxrs_tex_device_attach(was == null ? null : &o, now == null ? null : &n);
        Rethrow();
    }

    /// <summary>A new Vulkan image for owned name <paramref name="gl"/>, replacing whatever the name held; null when it waits
    /// for room or was refused.</summary>
    internal static ImageId Create(VkBackend vk, uint gl, Format f, int w, int h, int mips, bool grey, in SamplerDesc s, string label)
    {
        OnDevice on = On(vk);
        AskView ask = Asked(gl, f, w, h, mips, grey, in s);
        byte[] l = Encoding.UTF8.GetBytes(label);
        uint id;
        fixed (byte* p = l) id = cxrs_tex_device_create(&on, &ask, p, (nuint)l.Length);
        Rethrow();
        return new ImageId(id);
    }

    /// <summary>Begin an asynchronous transfer-queue texture creation for fresh streaming name <paramref name="gl"/>.</summary>
    internal static ImageId BeginAsync(VkBackend vk, uint gl, Format f, int w, int h, int mips, bool grey,
                                       in SamplerDesc s, string label, out SamplerId samplerId, out long bytes, out bool parked)
    {
        OnDevice on = On(vk);
        AskView ask = Asked(gl, f, w, h, mips, grey, in s);
        byte[] l = Encoding.UTF8.GetBytes(label);
        Made made;
        fixed (byte* p = l) cxrs_tex_device_begin(&on, &ask, p, (nuint)l.Length, &made);
        Rethrow();
        (samplerId, bytes, parked) = (new SamplerId(made.Sampler), made.Bytes, made.Parked != 0);
        return new ImageId(made.Image);
    }

    /// <summary>Seat a previously <see cref="BeginAsync"/>'d image into the mirror and mint its bindless index.</summary>
    internal static bool CompleteAsync(VkBackend vk, uint gl, ImageId img, SamplerId samplerId, Format f, int w, int h,
                                       int mips, bool grey, in SamplerDesc s, string label, long bytes)
    {
        if (_s.Dev != vk) return false;
        OnDevice on = On(vk);
        AskView ask = Asked(gl, f, w, h, mips, grey, in s);
        Made made = new() { Image = img.Value, Sampler = samplerId.Value, Bytes = bytes };
        byte[] l = Encoding.UTF8.GetBytes(label);
        fixed (byte* p = l) cxrs_tex_device_seat(&on, &ask, p, (nuint)l.Length, &made);
        return true;
    }

    /// <summary><paramref name="p"/>'s bytes at <paramref name="texels"/> under <paramref name="gl"/>, a name that holds
    /// nothing: every level it brings, and the rest mipped on the device.</summary>
    internal static Went Put(VkBackend vk, uint gl, in TexRegistry.UploadPicture p, byte* texels, in SamplerDesc s, string label, out int level)
        => Put(vk, gl, in p, texels, in s, label, tag: null, out level);

    /// <summary><see cref="Put"/> over the transfer lane, of a picture that goes up as it is: <see cref="Complete"/> seats it
    /// once <see cref="Poll"/> gives <paramref name="tag"/> back.</summary>
    internal static Went PutLater(VkBackend vk, uint gl, in TexRegistry.UploadPicture p, byte* texels, in SamplerDesc s, string label, uint tag, out int level)
        => Put(vk, gl, in p, texels, in s, label, (uint?)tag, out level);

    private static Went Put(VkBackend vk, uint gl, in TexRegistry.UploadPicture p, byte* texels, in SamplerDesc s, string label, uint? tag, out int level)
    {
        OnDevice on = On(vk);
        byte[] l = Encoding.UTF8.GetBytes(label);
        int at = 0;
        Went went;
        fixed (byte* name = l)
        {
            JobView job = new() { Picture = p, Texels = texels, Label = name, LabelLen = (nuint)l.Length, Sampler = VkBackend.Ffi(in s), Gl = gl };
            went = tag is { } t ? cxrs_tex_device_put_later(&on, &job, t, &at) : cxrs_tex_device_put(&on, &job, &at);
        }
        level = at;
        if (went == Went.Level) vk.SayRefusals();
        Rethrow();
        return went;
    }

    /// <summary><paramref name="tag"/>'s image goes under its name; false when the device changed meanwhile.</summary>
    internal static bool Complete(VkBackend vk, uint tag)
    {
        OnDevice on = On(vk);
        return cxrs_tex_device_complete(&on, tag) != 0;
    }

    /// <summary>Nobody wants <paramref name="tag"/>'s image any more.</summary>
    internal static void Abandon(VkBackend vk, uint tag)
    {
        OnDevice on = On(vk);
        cxrs_tex_device_abandon(&on, tag);
    }

    /// <summary>The device the transfer lane was on is gone, and every image on its way with it.</summary>
    internal static void DropMoving() => cxrs_tex_device_drop_moving();

    /// <summary>Images the transfer lane is moving.</summary>
    internal static int MovingForCheck => (int)cxrs_tex_device_moving();

    /// <summary>Can the transfer lane take <paramref name="bytes"/> more now?</summary>
    internal static bool HasStaging(VkBackend vk, long bytes)
    {
        OnDevice on = On(vk);
        return cxrs_tex_device_has_staging(&on, bytes) != 0;
    }

    /// <summary>Tags one call hands back at most.</summary>
    private const int TagCap = 1024;

    /// <summary>Sends what the transfer lane holds; <paramref name="refused"/> gets the tags its queue would not take.</summary>
    internal static void Send(VkBackend vk, List<uint> refused)
    {
        OnDevice on = On(vk);
        uint* t = stackalloc uint[TagCap];
        int n = (int)cxrs_tex_device_send(&on, t, TagCap);
        for (int i = 0; i < n; i++) refused.Add(t[i]);
    }

    /// <summary>Every transfer that is done, onto <paramref name="done"/>; returns how many.</summary>
    internal static int Poll(VkBackend vk, List<uint> done)
    {
        OnDevice on = On(vk);
        uint* t = stackalloc uint[TagCap];
        int all = 0, n;
        do
        {
            n = (int)cxrs_tex_device_poll(&on, t, TagCap);
            for (int i = 0; i < n; i++) done.Add(t[i]);
            all += n;
        } while (n == TagCap);
        return all;
    }

    /// <summary>Moves the flipbooks and the ripples the slots hold on by so many seconds, each onto the image its slot draws.</summary>
    internal static Moved StepMotion(VkBackend? vk, float cycles, float ripples)
    {
        OnDevice on = On(vk);
        Moved m;
        cxrs_tex_device_step(&on, cycles, ripples, &m);
        if (m.Refused != 0) vk?.SayRefusals();
        return m;
    }

    /// <summary>For a check: a cell of <paramref name="sheet"/>, or <paramref name="ripple"/> as it stands, into <paramref name="gl"/>'s image.</summary>
    internal static Moved ShowForCheck(VkBackend? vk, uint gl, TexMotion.Sheet sheet, int frame, TexMotion.Ripple ripple)
    {
        OnDevice on = On(vk);
        Moved m;
        cxrs_tex_device_show(&on, gl, sheet.At, frame, ripple.At, &m);
        return m;
    }

    /// <summary>Level <paramref name="level"/> of <paramref name="gl"/>'s texels: onto its image, or kept for when it has room.</summary>
    internal static bool Upload(VkBackend vk, uint gl, int level, ReadOnlySpan<byte> bytes)
    {
        OnDevice on = On(vk);
        fixed (byte* p = bytes)
            if (cxrs_tex_device_upload(&on, gl, level, p, (nuint)bytes.Length) != 0) return true;
        vk.SayRefusals();
        return false;
    }

    /// <summary>Fill <paramref name="gl"/>'s levels below the first from it, now or once it has room.</summary>
    internal static void GenerateMips(VkBackend vk, uint gl)
    {
        OnDevice on = On(vk);
        cxrs_tex_device_generate_mips(&on, gl);
    }

    /// <summary><paramref name="gl"/> is a copy of <paramref name="src"/>'s texels under sampler <paramref name="s"/>.</summary>
    internal static bool Clone(uint src, uint gl, in SamplerDesc s)
    {
        if (_s.Dev is not VkBackend vk) return false;
        OnDevice on = On(vk);
        VkNative.SamplerDescFfi sampler = VkBackend.Ffi(in s);
        return cxrs_tex_device_clone(&on, src, gl, &sampler) != 0;
    }

    /// <summary>The GL name died: its mirror and its index go after the frames in flight.</summary>
    internal static void Forget(uint gl)
    {
        if (_s.Dev is not VkBackend vk) return;
        OnDevice on = On(vk);
        cxrs_tex_device_forget(&on, gl);
    }

    private static bool Evict(long bytes)
    {
        if (_s.Dev is not VkBackend vk) return false;
        OnDevice on = On(vk);
        bool freed = cxrs_tex_device_evict(&on, bytes) != 0;
        Rethrow();
        return freed;
    }

    private static void Restore()
    {
        if (_s.Dev is not VkBackend vk || RustHost.P19TexVkParkedLen() == 0) return;
        OnDevice on = On(vk);
        cxrs_tex_device_frame_end(&on);
        Rethrow();
    }

    /// <summary>A texture whose mirror could not be made draws with the null index; logged a few times, then counted.</summary>
    internal static void Refuse(string why)
    {
        OnDevice on = On(_s.Dev);
        byte[] w = Encoding.UTF8.GetBytes(why);
        fixed (byte* p = w) cxrs_tex_device_refuse(&on, p, (nuint)w.Length);
        Rethrow();
    }

    /// <summary>Bring <paramref name="copy"/> up to the master palette, or to <paramref name="rgba"/> when there is one.</summary>
    internal static void SendPalette(VkBackend vk, ref PltPalettes.VkCopy copy, string label, ReadOnlySpan<byte> rgba, long sends)
    {
        OnDevice on = On(vk);
        long was = copy.Sends;
        byte[] l = Encoding.UTF8.GetBytes(label);
        fixed (PltPalettes.VkCopy* c = &copy) fixed (byte* p = l) fixed (byte* px = rgba)
            cxrs_tex_palette_send(&on, c, p, (nuint)l.Length, px, (nuint)rgba.Length, sends);
        if (copy.Sends == was) vk.SayRefusals();
        Rethrow();
    }

    /// <summary>The golden's hold on the readback's size, so the pieces run on a card whose system RAM always has room.</summary>
    internal static void CapReadbackForCheck(long most) => cxrs_tex_device_cap_readback(most);

    /// <summary>Every piece read back is refused: a golden's stand-in for a device that went away.</summary>
    internal static void FailReadsForCheck(bool fail) => cxrs_tex_device_fail_reads(fail ? (byte)1 : (byte)0);

    /// <summary>Do both sides lay the mirrored structs out alike?</summary>
    private static bool LayoutsMatch()
        => cxrs_tex_device_abi_size(0) == (nuint)sizeof(OnDevice) && cxrs_tex_device_abi_size(1) == (nuint)sizeof(AskView)
        && cxrs_tex_device_abi_size(2) == (nuint)sizeof(Made) && cxrs_tex_device_abi_size(3) == (nuint)sizeof(HostCalls)
        && cxrs_tex_device_abi_size(4) == (nuint)sizeof(VkBackend.LentCalls) && cxrs_tex_device_abi_size(5) == (nuint)sizeof(JobView)
        && cxrs_tex_device_abi_size(6) == (nuint)sizeof(PltPalettes.Table) && cxrs_tex_device_abi_size(7) == (nuint)sizeof(PltPalettes.VkCopy)
        && cxrs_tex_device_abi_size(8) == (nuint)sizeof(Moved);
}
