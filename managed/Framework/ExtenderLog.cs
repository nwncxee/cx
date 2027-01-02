using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Injected logger, writing stderr plus the <see cref="LogParts"/>. The files land in $HOME (/tmp only if
/// $HOME is unset) because the Steam Linux Runtime gives the game a container-private /tmp the host cannot see. Never
/// blocks the caller: <see cref="Info(string)"/> enqueues and a background thread writes and rolls, so a line queued
/// microseconds before a crash can be lost -- unless <see cref="Synchronous"/> or <see cref="AlwaysNow"/> wrote it.</summary>
public sealed class ExtenderLog
{
    private static readonly LogParts _parts = new(UserFolders.Logs);

    /// <summary>Every line is on disk before its call returns: set by <c>alloy.gpudebug=1</c>, so the log of a crash
    /// ends at the crash. Costs a file write per line on the caller's thread, and the roll when one falls due.</summary>
    public static bool Synchronous;

    private static readonly ConcurrentQueue<string> _queue = new();
    private static readonly AutoResetEvent _wake = new(false);
    private static readonly object _fileLock = new();
    private static Thread? _writer;
    private static long _queued;
    private static long _written;

    /// <summary>How long <see cref="Flush"/> waits for the writer before it gives up.</summary>
    private const int FlushBudgetMs = 2000;

    /// <summary>A self-check's ear: an instance with a tap sends its lines here instead of to the file, so a check
    /// gives its own instance one and no other line is diverted.</summary>
    internal Action<string>? Tap;

    /// <summary>One line to cx.log; the same write as <see cref="Always"/>.</summary>
    public void Info(string message) => Always(message);

    /// <summary>Escape CR, LF, and C0/DEL/C1 control characters so untrusted server strings cannot forge log lines
    /// or inject terminal escape sequences into <c>cx.log</c> or stderr.</summary>
    public static string SanitizeLine(string message)
    {
        if (string.IsNullOrEmpty(message)) return "";
        bool clean = true;
        for (int i = 0; i < message.Length; i++)
        {
            char c = message[i];
            if (c < ' ' || c == '\u007F' || (c >= '\u0080' && c <= '\u009F')) { clean = false; break; }
        }
        if (clean) return message;
        var sb = new System.Text.StringBuilder(message.Length + 8);
        for (int i = 0; i < message.Length; i++)
        {
            char c = message[i];
            if (c == '\r') sb.Append("\\r");
            else if (c == '\n') sb.Append("\\n");
            else if (c == '\t') sb.Append("\\t");
            else if (c < ' ' || c == '\u007F' || (c >= '\u0080' && c <= '\u009F'))
                sb.Append("\\x").Append(((int)c).ToString("x2"));
            else sb.Append(c);
        }
        return sb.ToString();
    }

    /// <summary>One line to cx.log, queued for the writer thread (or the tap).</summary>
    public void Always(string message)
    {
        string safe = SanitizeLine(message);
        if (Tap != null) { Tap(safe); return; }
        _queue.Enqueue($"{DateTime.Now:O} [cx] {safe}");
        Interlocked.Increment(ref _queued);
        if (_writer == null)
        {
            _writer = new Thread(Drain) { IsBackground = true, Name = "cx-log" };
            _writer.Start();
        }
        if (Synchronous) WriteQueued();
        else _wake.Set();
    }

    /// <summary><see cref="Always"/>, on disk before it returns: for the line a crash may follow at once.</summary>
    public void AlwaysNow(string message)
    {
        Always(message);
        WriteQueued();
    }

    private const int RetryInitialMs = 50;
    private const int RetryMaxMs = 1000;

    private static void Drain()
    {
        Affinity.ClearThis();
        int retryMs = 0;
        while (true)
        {
            if (retryMs > 0) _wake.WaitOne(retryMs);
            else _wake.WaitOne();
            bool pending = WriteQueued();
            retryMs = pending ? (retryMs == 0 ? RetryInitialMs : Math.Min(retryMs * 2, RetryMaxMs)) : 0;
        }
    }

    /// <summary>Write and flush everything queued, closing the OS log handle at the end of the batch. Returns true when
    /// lines remain buffered because another process temporarily held a sharing lock on the log file.</summary>
    private static bool WriteQueued()
    {
        lock (_fileLock)
        {
            long prevPending = _parts.PendingCount;
            long n = 0;
            cxrs_panic_log_writer_starts();
            while (_queue.TryDequeue(out var l))
            {
                Console.Error.WriteLine(l);
                _parts.Write(l);
                n++;
            }
            _parts.Flush();
            WriterEnds();
            long settled = n + prevPending - _parts.PendingCount;
            if (settled > 0) Interlocked.Add(ref _written, settled);
            return _parts.HasPending;
        }
    }

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_panic_log_writer_starts();

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe void cxrs_panic_log_writer_ends(byte* path, nuint len);

    /// <summary>The files are closed again after <c>cxrs_panic_log_writer_starts</c>. A Rust panic writes its last line
    /// into the log itself, between two batches, and hears here which file that is. The caller holds the lock.</summary>
    private static unsafe void WriterEnds()
    {
        byte[] path = _parts.TakeNewPath() is { } moved ? Encoding.UTF8.GetBytes(moved) : [];
        fixed (byte* p = path) cxrs_panic_log_writer_ends(p, (nuint)path.Length);
    }

    /// <summary>The folder cx.log is written to now.</summary>
    internal static string Dir { get { lock (_fileLock) return _parts.Dir; } }

    /// <summary>Carry cx.log, with every line this launch wrote so far, into <paramref name="dir"/> and go on there.</summary>
    internal static void MoveTo(string dir)
    {
        WriteQueued();
        lock (_fileLock)
        {
            long prevPending = _parts.PendingCount;
            cxrs_panic_log_writer_starts();
            _parts.MoveTo(dir);
            WriterEnds();
            long settled = prevPending - _parts.PendingCount;
            if (settled > 0) Interlocked.Add(ref _written, settled);
        }
    }

    /// <summary>Everything queued so far onto disk, then cx.log as it stands copied to cx-report.log beside it.</summary>
    internal static LogParts.Saved SaveReport()
    {
        WriteQueued();
        lock (_fileLock)
        {
            long prevPending = _parts.PendingCount;
            cxrs_panic_log_writer_starts();
            LogParts.Saved saved = _parts.SaveReport();
            WriterEnds();
            long settled = prevPending - _parts.PendingCount;
            if (settled > 0) Interlocked.Add(ref _written, settled);
            return saved;
        }
    }

    /// <summary>Wait until every line queued before the call is on disk, or false once the writer has taken longer
    /// than the budget. Off-device only (the self-checks): a caller that reads the file asks <see cref="Checker.ExpectFlushed"/>.</summary>
    public static bool Flush(int budgetMs = FlushBudgetMs)
    {
        long want = Interlocked.Read(ref _queued);
        _wake.Set();
        long end = Environment.TickCount64 + budgetMs;
        while (Interlocked.Read(ref _written) < want && Environment.TickCount64 < end)
            BlockingWait.Sleep(1, "self-checks only, never a frame hook");
        return Interlocked.Read(ref _written) >= want;
    }

    /// <summary>Lines queued and not yet on disk.</summary>
    internal static long Unwritten => Interlocked.Read(ref _queued) - Interlocked.Read(ref _written);

    /// <summary>Whether the logger currently holds an open OS file handle (off-device checks).</summary>
    internal static bool IsHandleOpen { get { lock (_fileLock) return _parts.IsHandleOpen; } }

    /// <summary>Everything queued so far onto disk on the calling thread: the host's last word before it returns.</summary>
    public static void FlushNow() => WriteQueued();

    /// <summary>Off-device: a tapped log hears its lines and the file does not; an <see cref="AlwaysNow"/> line is
    /// in the file before it returns. Oracle: the file's own bytes and the literals written here.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var heard = new List<string>();
        var ear = new ExtenderLog { Tap = heard.Add };
        string quiet = $"ExtenderLog.SelfCheck: tapped, never in the file {Environment.TickCount64}";
        ear.Info("plain");
        ear.Info(quiet);
        bool flushed = Flush();
        bool honest;
        lock (_fileLock)
        {
            log.Info("ExtenderLog.SelfCheck: a line the held writer cannot write yet");
            honest = !Flush(20);
        }
        flushed &= Flush();
        bool tapped = heard.Count == 2 && heard[0] == "plain" && heard[1] == quiet && !TailHas(quiet);
        string mark = $"ExtenderLog.SelfCheck: on disk before return {Environment.TickCount64}";
        log.AlwaysNow(mark);
        bool now = TailHas(mark);
        bool released = !IsHandleOpen;
        log.Info(now && tapped && flushed && honest && released ? "ExtenderLog.SelfCheck: passed"
                 : !honest ? "ExtenderLog.SelfCheck: FAILED -- the log flush said done while the held writer had a line to write"
                 : !flushed ? $"ExtenderLog.SelfCheck: FAILED -- the log flush gave up with {Unwritten} line(s) not yet written"
                 : !tapped ? $"ExtenderLog.SelfCheck: FAILED -- a tapped log heard [{string.Join("|", heard)}]"
                 : !released ? "ExtenderLog.SelfCheck: FAILED -- the log handle stayed open after Flush"
                 : "ExtenderLog.SelfCheck: FAILED -- an AlwaysNow line was not in the file when the call returned");
    }

    /// <summary>Does the log file's last few KiB hold <paramref name="text"/>? Off-device only.</summary>
    internal static bool TailHas(string text)
    {
        try
        {
            string path;
            lock (_fileLock) path = _parts.ActivePath;
            using var f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            f.Seek(Math.Max(0, f.Length - 8192), SeekOrigin.Begin);
            return new StreamReader(f).ReadToEnd().Contains(text, StringComparison.Ordinal);
        }
        catch (IOException) { return false; }
    }
}
