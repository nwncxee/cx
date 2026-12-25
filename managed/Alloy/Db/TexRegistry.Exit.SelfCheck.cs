using System;
using System.Diagnostics;
using System.Threading;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

/// <summary>The host's end with the decode workers at work, as a client that quits in the middle of an area leaves them.</summary>
internal static unsafe partial class TexRegistry
{
    private sealed class ExitState
    {
        /// <summary>Workers inside a job that goes on, and jobs begun.</summary>
        public int Held, Begun;
    }
    private static readonly ExitState _exit = new();

    /// <summary>Found test: a process ends at once, and with its own exit code, while every decode worker is in the middle of a
    /// job: some in one that goes on and on, the others from one short job to the next. The boot's last act off the client; the
    /// other half of the check is the host's exit code, which <c>tools/selfcheck/run.sh</c> and <c>run-demo.sh</c> read. Nothing
    /// is put back: there is nothing after it.</summary>
    internal static void QuitMidDecode(ExtenderLog log)
    {
        const string Name = "TexRegistry.QuitMidDecode.SelfCheck";
        const int Jobs = 1000, LimitMs = 10_000;
        var check = new Checker(log, Name);
        byte[] file = new DecodeScript().Ms(894720068, 128, 128, 8, 8);
        int going = Math.Max(1, Workers / 2);
        _stand.Locate = (string resref, ushort? type, bool raw, out TexLocation loc, out TexKind found, out string? why) =>
        {
            (loc, found, why) = (new TexLocation(KindLoose, 0, resref, 0, 1, 1, false, DdsResType), TexKind.Plain, null);
            return type is null;
        };
        _stand.Decode = j =>
        {
            bool stays = Interlocked.Increment(ref _exit.Begun) <= going;
            long until = Stopwatch.GetTimestamp() + LimitMs * Stopwatch.Frequency / 1000;
            if (stays) Interlocked.Increment(ref _exit.Held);
            do
            {
                Decode(j, file);
                FreeData(j);
                j.Bytes = 0;
            } while (stays && Stopwatch.GetTimestamp() < until);
            if (stays) log.Always($"{Name}: FAILED -- the process did not end within {LimitMs} ms of its workers' jobs");
            return null;
        };
        Renderer.TexPreview.V = true;
        _stand.ByHand = false;
        StartWorker();
        for (int k = 0; k < Jobs; k++) Acquire($"cx_quit_{k}");
        bool busy = Soon(() => Volatile.Read(ref _exit.Held) == going && Volatile.Read(ref _exit.Begun) > 2 * Workers);
        check.Expect(busy, $"precondition: {_exit.Held} of {going} workers stay in a job, and {_exit.Begun} jobs were begun");
        // what the client runs as its window goes, the workers still at it
        CX.Services.ClientExit.Quit();
        long blocks = RustHost.MdlBlocksLive;
        KeptSelfCheck.Drop();
        KeptBlock.SettleForCheck();
        check.Expect(RustHost.MdlBlocksLive == blocks + 1, "the memory of a model is not given back once the client quits");
        log.Info(check.Ok ? $"{Name}: passed so far -- the process ends with {going} of {Workers} workers in a job and {InFlight} textures on their way"
                          : $"{Name}: FAILED");
    }
}
