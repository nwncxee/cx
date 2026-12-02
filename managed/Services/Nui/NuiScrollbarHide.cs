using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// NUI scrollbar visibility thin wrapper backed by <c>cx_host::services::nui_scrollbars</c>.
/// </summary>
internal static unsafe class NuiScrollbarHide
{
    private sealed class NoticeState { public ExtenderLog? Log; }
    private static readonly NoticeState S = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        _ = (NuiKnobs.Enabled, NuiKnobs.AutoHide, NuiKnobs.HoverBars);
        RustHost.NuiScrollbarHideInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnFailNotice);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFailNotice(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(S.Log, msg);
    }

    internal static bool Fits(int axis, float w, float h, float target) => RustHost.NuiScrollFits(axis, w, h, target);

    /// <summary>Off-device: tests Rust fit guard, SysV rect unpacking, and command-buffer alpha scaling.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(Fits(0, 8, 100, 100) && !Fits(0, 8, 100, 100.5f), "vertical: fits up to the track length");
        check.Expect(Fits(1, 100, 8, 100) && !Fits(1, 100, 8, 101) && Fits(1, 4, 8, 16), "horizontal: at least twice the height");
        long bits = (long)(uint)BitConverter.SingleToInt32Bits(12.5f) | (long)BitConverter.SingleToInt32Bits(-3f) << 32;
        RustHost.NuiScrollUnpackPair(BitConverter.Int64BitsToDouble(bits), out float lo, out float hi);
        check.Expect(lo == 12.5f && hi == -3f, "an xmm-packed (x, y) unpacks bit for bit");

        byte* mem = (byte*)NativeMemory.AllocZeroed(512);
        byte* buf = (byte*)NativeMemory.AllocZeroed(0x78);
        byte* cb = (byte*)NativeMemory.AllocZeroed(0x40);
        try
        {
            new NkCommandBuffer((IntPtr)cb).Base = (IntPtr)buf;
            new NkBuffer((IntPtr)buf).Memory = (IntPtr)mem;
            Span<byte> bytes = new(mem, 512);
            void Cmd(int off, int type, int next, uint color, int at)
            {
                var c = new NkBuffer((IntPtr)buf).CommandAt((ulong)off);
                c.Type = type;
                c.Next = (ulong)next;
                if (at != 0) BitConverter.TryWriteBytes(new Span<byte>(mem, 512)[(off + at)..], color);
            }
            Cmd(0, 5, 0x20, 0xff102030, 0x1a);
            new NkBuffer((IntPtr)buf).Allocated = 0x1c;
            ulong from = RustHost.NuiScrollMarkCmdBuf((nint)cb);
            Cmd(0x20, 5, 0x40, 0xff102030, 0x1a);
            Cmd(0x40, 17, 0x78, 0x80ffffff, 0x30);
            Cmd(0x78, 16, 0xb8, 0xffffffff, 0x18);
            BitConverter.TryWriteBytes(bytes[(0x78 + 0x1c)..], 0xff00ff00);
            new NkCommandBuffer((IntPtr)cb).End = 0xb8;
            RustHost.NuiScrollScaleCmdBuf((nint)cb, from, 0.5f);
            check.Expect(from == 0x20 && mem[0x1a + 3] == 0xff, "the mark is the aligned front; a command before it is untouched");
            check.Expect(mem[0x20 + 0x1a + 3] == 0x80 && mem[0x20 + 0x1a] == 0x30, "a filled rect's alpha halves, its colour stays");
            check.Expect(mem[0x40 + 0x30 + 3] == 0x40, "an image's alpha halves");
            check.Expect(mem[0x78 + 0x18 + 3] == 0x80 && mem[0x78 + 0x1c + 3] == 0x80, "text: background and foreground both");
            byte* moved = (byte*)NativeMemory.AllocZeroed(512);
            Buffer.MemoryCopy(mem, moved, 512, 512);
            new NkBuffer((IntPtr)buf).Memory = (IntPtr)moved;
            RustHost.NuiScrollScaleCmdBuf((nint)cb, 0x40, 0f);
            check.Expect(moved[0x40 + 0x30 + 3] == 0 && mem[0x40 + 0x30 + 3] == 0x40, "the walk follows a buffer that moved");
            NativeMemory.Free(moved);
        }
        finally
        {
            NativeMemory.Free(mem);
            NativeMemory.Free(buf);
            NativeMemory.Free(cb);
        }
        log.Info(check.Ok ? "NuiScrollbarHide.SelfCheck: passed" : "NuiScrollbarHide.SelfCheck: FAILED");
    }
}
