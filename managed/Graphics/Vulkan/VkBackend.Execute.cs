using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>Submits and their WhenDone work. A list's recorded bytes go to Rust in one call with a token for each of
/// its WhenDone callbacks; the callbacks stay here, in a table by token, because a managed delegate cannot cross.
/// Every token is completed exactly once: by <see cref="DrainWhenDone"/> when Rust took it (ran or never-ran, as
/// Rust reports), here as never-ran when a call refused it without taking it (<c>out_taken</c> 0), and at
/// <see cref="Dispose"/> for any left live.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>Completions one drain call reads; a full read reads again.</summary>
    private const int DrainBatch = 64;

    /// <summary>WhenDone callbacks by slot; token = slot + 1, so token 0 is never live.</summary>
    private WhenDoneCall[] _calls = new WhenDoneCall[64];
    /// <summary>Free slots, a stack; <see cref="_callsUsed"/> slots have ever been handed out.</summary>
    private int[] _freeSlots = new int[64];
    private int _freeCount, _callsUsed, _callsLive;
    /// <summary>The WhenDone work a list carried into the submit being made, reused.</summary>
    private readonly List<WhenDoneCall> _carried = new(16);
    /// <summary>The tokens of <see cref="_carried"/>, reused.</summary>
    private uint[] _tokens = new uint[16];
    /// <summary>Above zero while a WhenDone callback runs: it must not submit, hold or wait.</summary>
    private int _inWhenDone;

    private uint TokenFor(in WhenDoneCall c)
    {
        int slot;
        if (_freeCount > 0) slot = _freeSlots[--_freeCount];
        else
        {
            if (_callsUsed == _calls.Length)
            {
                Array.Resize(ref _calls, _calls.Length * 2);
                Array.Resize(ref _freeSlots, _freeSlots.Length * 2);
            }
            slot = _callsUsed++;
        }
        _calls[slot] = c;
        _callsLive++;
        return (uint)slot + 1;
    }

    /// <summary>Run token <paramref name="token"/>'s callback once and free its slot first, so the callback may make
    /// more. A token not live (never handed out, or already completed) is a misuse, counted and ignored.</summary>
    private void Complete(uint token, bool ran)
    {
        int slot = (int)token - 1;
        if (token == 0 || slot >= _callsUsed || _calls[slot].Fn == null)
        {
            Fault($"WhenDone token {token} came back but is not live");
            return;
        }
        WhenDoneCall c = _calls[slot];
        _calls[slot] = default;
        _freeSlots[_freeCount++] = slot;
        _callsLive--;
        _inWhenDone++;
        try { c.Fn(c.Arg, ran); }
        finally { _inWhenDone--; }
    }

    /// <summary>Take <paramref name="list"/>'s WhenDone work into <see cref="_carried"/> and give each a token in
    /// <see cref="_tokens"/>; returns how many.</summary>
    private int TakeTokens(CommandList list)
    {
        _carried.Clear();
        list.TakeWhenDone(_carried);
        int n = _carried.Count;
        if (_tokens.Length < n) Array.Resize(ref _tokens, Math.Max(n, _tokens.Length * 2));
        for (int i = 0; i < n; i++) _tokens[i] = TokenFor(_carried[i]);
        _carried.Clear();
        return n;
    }

    /// <summary>The first <paramref name="n"/> tokens a refusing call did not take, told they never ran.</summary>
    private void RefuseTokens(int n)
    {
        for (int i = 0; i < n; i++) Complete(_tokens[i], false);
    }

    /// <summary>Every token still live, told it never ran: at disposal, after Rust's last completions are drained.</summary>
    private void RefuseLiveTokens()
    {
        for (int slot = 0; slot < _callsUsed && _callsLive > 0; slot++)
            if (_calls[slot].Fn != null) Complete((uint)slot + 1, false);
    }

    /// <summary>Run the WhenDone work Rust has completed since the last drain, each once, in its order.</summary>
    private void DrainWhenDone()
    {
        if (_dev == IntPtr.Zero) return;
        WhenDoneDoneFfi* done = stackalloc WhenDoneDoneFfi[DrainBatch];
        System.Runtime.ExceptionServices.ExceptionDispatchInfo? first = null;
        nuint n;
        do
        {
            n = cxrs_vk_exec_when_done_drain(_dev, done, DrainBatch);
            for (nuint i = 0; i < n; i++)
            {
                // Rust has handed these tokens over for good: one callback throwing must not strand the rest
                try { Complete(done[i].Token, done[i].Ran != 0); }
                catch (Exception e) { first ??= System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(e); }
            }
        } while (n == DrainBatch);
        first?.Throw();
    }

    /// <summary>The list's name as UTF-8 without the terminator <see cref="CommandList.NameUtf8"/> carries.</summary>
    private static ReadOnlySpan<byte> ListName(CommandList list)
    {
        ReadOnlySpan<byte> n = list.NameUtf8;
        return n.Length > 0 && n[^1] == 0 ? n[..^1] : n;
    }

    /// <summary>Record <paramref name="list"/> into one command buffer and run it: an <see cref="CommandList.Async"/>
    /// one on the async queue, after every graphics submit before it.</summary>
    public bool Submit(CommandList list) => Submit(list, 0);

    /// <summary>Run <paramref name="list"/> on the async queue beside the graphics work instead of after it.</summary>
    internal bool SubmitAlongside(CommandList list) => Submit(list, SubmitBeside);

    private bool Submit(CommandList list, uint flags)
    {
        if (!OnThread("Submit")) return false;
        if (_inWhenDone > 0) return Fault($"list {list.Name} was submitted from WhenDone work, which must not submit");
        if (list.Async) flags |= SubmitAsync;
        ReadOnlySpan<byte> bytes = list.TakePendingBytes(), name = ListName(list);
        int n = TakeTokens(list);
        ulong stamp = 0;
        byte taken = 0, s;
        fixed (byte* b = bytes) fixed (byte* nm = name) fixed (uint* t = _tokens)
        {
            var sl = new SubmitListFfi
            {
                Bytes = (IntPtr)b, Len = (nuint)bytes.Length, Name = (IntPtr)nm, NameLen = (nuint)name.Length,
                Tokens = (IntPtr)t, TokensLen = (nuint)n, Flags = flags,
            };
            s = cxrs_vk_exec_submit(_dev, &sl, &stamp, &taken);
        }
        if (taken == 0) RefuseTokens(n);
        DrainWhenDone();
        return Ok(s);
    }

    /// <summary>Hold <paramref name="list"/> for the present: its stream is checked and kept now, and recorded ahead
    /// of the present's own work when the present (or the next submit or wait, whichever comes first) queues it, so
    /// the two travel in one submit. False when it was not held: a malformed stream, a closing or lost device, a
    /// list being recorded, or an earlier held list that could not be queued.</summary>
    internal bool HoldForPresent(CommandList list)
    {
        if (!OnThread("HoldForPresent")) return false;
        if (_inWhenDone > 0) return Fault($"list {list.Name} was held from WhenDone work, which must not submit");
        if (list.Async) return Fault($"list {list.Name} is for the async queue; only a graphics list rides the present");
        ReadOnlySpan<byte> bytes = list.TakePendingBytes();
        int n = TakeTokens(list);
        byte held = 0, taken = 0, s;
        fixed (byte* b = bytes) fixed (uint* t = _tokens)
            s = cxrs_vk_exec_hold_for_present(_dev, b, (nuint)bytes.Length, t, (nuint)n, &held, &taken);
        if (taken == 0) RefuseTokens(n);
        DrainWhenDone();
        return Ok(s) && held != 0;
    }

    /// <summary>Hold <paramref name="list"/> behind the list already held for the present when there is one, or on
    /// its own otherwise, so the world frame, GUI and present are recorded together and travel in one submit. False
    /// when it was not held, as <see cref="HoldForPresent"/>.</summary>
    internal bool HoldOrAppendForPresent(CommandList list)
    {
        if (!OnThread("HoldOrAppendForPresent")) return false;
        if (_inWhenDone > 0) return Fault($"list {list.Name} was held from WhenDone work, which must not submit");
        if (list.Async) return Fault($"list {list.Name} is for the async queue; only a graphics list rides the present");
        ReadOnlySpan<byte> bytes = list.TakePendingBytes();
        int n = TakeTokens(list);
        byte taken = 0, s;
        fixed (byte* b = bytes) fixed (uint* t = _tokens)
            s = cxrs_vk_exec_hold_or_append(_dev, b, (nuint)bytes.Length, t, (nuint)n, &taken);
        if (taken == 0) RefuseTokens(n);
        DrainWhenDone();
        return Ok(s);
    }

    /// <summary>Run <paramref name="fn"/>(<paramref name="arg"/>, ran) once the timeline passes <paramref name="stamp"/>, a
    /// <see cref="FreeStamp"/>. Told it never ran when the device goes first. Pass a cached delegate.</summary>
    internal void WhenPassed(long stamp, Action<int, bool> fn, int arg)
    {
        if (!OnThread("WhenPassed")) { fn(arg, false); return; }
        uint token = TokenFor(new WhenDoneCall(fn, arg));
        byte taken = 0;
        cxrs_vk_exec_when_passed(_dev, (ulong)Math.Max(stamp, 0), token, &taken);
        if (taken == 0) Complete(token, false);
        DrainWhenDone();
    }

    /// <summary>The timeline value something freed now is free at, for <see cref="WhenPassed"/>. Off the device's
    /// thread it is a value that never passes, so nothing is reused early on a refused read.</summary>
    internal long FreeStamp => OnThread("FreeStamp") ? (long)Math.Min(cxrs_vk_exec_free_stamp(_dev), long.MaxValue) : long.MaxValue;

    /// <summary>Wait for everything submitted, then run the WhenDone work it completed.</summary>
    internal bool WaitSubmitted()
    {
        if (!OnThread("WaitSubmitted")) return false;
        if (_inWhenDone > 0) return Fault("a wait from WhenDone work, which must not wait");
        bool ok = Ok(cxrs_vk_exec_wait_submitted(_dev));
        DrainWhenDone();
        return ok;
    }

    /// <summary>May Rust submit <paramref name="list"/> for a caller here? Not from <see cref="CommandList.WhenDone"/> work.</summary>
    internal bool MaySubmit(string list)
        => _inWhenDone == 0 || Fault($"list {list} was submitted from WhenDone work, which must not submit");

    /// <summary>A submit or a wait Rust made returned: run the WhenDone work it completed, and hand on what it refused.</summary>
    internal void Landed()
    {
        SayRefusals();
        DrainWhenDone();
    }

    /// <summary>Graphics submits so far: the timeline value the last one signals, so a buffer held for the present
    /// signals one more once it goes out. Zero off the device's thread.</summary>
    internal long Submits => OnThread("Submits") ? (long)Math.Min(cxrs_vk_exec_submits(_dev), long.MaxValue) : 0;

    /// <summary>Wait until the graphics timeline reaches <paramref name="value"/>, then run the WhenDone work it
    /// completed. A value past what was submitted queues the held buffer first, so a wait on the held buffer's own
    /// value finishes rather than running out its limit.</summary>
    internal bool WaitFor(long value)
    {
        if (!OnThread("WaitFor")) return false;
        if (_inWhenDone > 0) return Fault("a wait from WhenDone work, which must not wait");
        if (value < 0) return Fault($"a wait for timeline value {value}");
        bool ok = Ok(cxrs_vk_exec_wait_for(_dev, (ulong)value));
        DrainWhenDone();
        return ok;
    }

    /// <summary>Wait out every frame in flight and run the work that waited on them: for transitions where departed
    /// ranges must return before the next area loads.</summary>
    internal bool FinishInFlight()
    {
        if (!OnThread("FinishInFlight")) return false;
        if (_inWhenDone > 0) return Fault("a wait from WhenDone work, which must not wait");
        bool ok = Ok(cxrs_vk_exec_finish_in_flight(_dev));
        DrainWhenDone();
        return ok;
    }

    /// <summary>Read <paramref name="b"/>, which the GPU wrote, into <paramref name="dst"/> (waits for that write).</summary>
    internal bool ReadBack(BufferId b, Span<byte> dst)
    {
        if (!OnThread("ReadBack")) return false;
        bool ok;
        fixed (byte* p = dst) ok = Ok(cxrs_vk_exec_read_back(_dev, b.Value, p, (nuint)dst.Length));
        DrainWhenDone();
        return ok;
    }

    /// <summary>Read a host-visible buffer from <paramref name="offset"/> into <paramref name="dst"/>, without a wait.</summary>
    internal bool ReadMapped(BufferId b, long offset, Span<byte> dst)
    {
        if (!OnThread("ReadMapped")) return false;
        fixed (byte* p = dst) return Ok(cxrs_vk_buf_read_mapped(_dev, b.Value, offset, p, (nuint)dst.Length));
    }

    /// <summary>A frame's recording begins on <paramref name="frame"/>.</summary>
    internal void BeginFrameRecording(CommandList frame)
    {
        _ = frame;
        if (!OnThread("BeginFrameRecording")) return;
        Recording = true;
        cxrs_vk_exec_frame_begin(_dev);
    }

    /// <summary>A frame is being recorded: its list has not gone out, so no wait covers what it draws.</summary>
    internal bool Recording { get; private set; }

    /// <summary>A frame's recording ended; <paramref name="submitted"/> when it submitted work.</summary>
    internal void EndFrameRecording(bool submitted)
    {
        if (OnThread("EndFrameRecording"))
        {
            Recording = false;
            cxrs_vk_exec_frame_end(_dev, B(submitted));
        }
        DrainWhenDone();
    }
}
