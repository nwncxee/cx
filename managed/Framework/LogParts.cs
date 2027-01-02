using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>cx.log and its older parts in one folder: cx.log, then cx.1.log to cx.4.log, oldest highest. Each instance
/// writes to a file it created itself, tracks it by OS file identity, and closes the OS handle on <see cref="Flush"/>
/// so external copy, zip, and upload tools on Windows never see a held write lock. Not thread-safe; the caller holds
/// the lock.</summary>
internal sealed class LogParts(string dir, long cap = LogParts.MaxPartBytes)
{
    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe nuint cxrs_log_utf8_trunc_len(byte* ptr, nuint len, nuint cap);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe nuint cxrs_log_keep_tail_start(byte* ptr, nuint len);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe byte cxrs_fs_file_id_path(byte* pathPtr, nuint pathLen, ulong* outVolume, ulong* outIndex);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern unsafe byte cxrs_fs_file_id_handle(nint handle, ulong* outVolume, ulong* outIndex);

    /// <summary>The still copy of cx.log a bug report attaches, beside it.</summary>
    internal const string ReportName = "cx-report.log";

    /// <summary>The most one part holds: players send logs over Discord.</summary>
    internal const long MaxPartBytes = 10_000_000;
    /// <summary>cx.log plus the numbered parts; the oldest is deleted first.</summary>
    internal const int MaxParts = 5;

    private const int HrSharingViolation = unchecked((int)0x80070020); // not-an-offset: Win32 ERROR_SHARING_VIOLATION
    private const int HrLockViolation = unchecked((int)0x80070021);    // not-an-offset: Win32 ERROR_LOCK_VIOLATION
    private const int LinuxEAgain = 11;
    private const int ReopenAttempts = 3;

    private readonly record struct FileId(ulong Volume, ulong Index);

    internal long Cap => cap;
    internal long PendingCap { get; set; } = cap;
    internal bool IsHandleOpen => _file != null;
    internal int PendingCount => _pending.Count;
    internal bool HasPending => _pending.Count > 0;
    internal string ActivePath => PathOf(_part);
    internal Func<string, FileMode, FileStream>? OpenStream;

    private StreamWriter? _file;
    private long _written;
    private bool _hasPart;
    private int _part;
    private bool _hasId;
    private FileId _id;
    private bool _writeFailed;
    private bool _saidOpenFailed;
    private readonly Queue<(string Line, int Bytes)> _pending = new();
    private long _pendingBytes;
    private long _droppedPending;
    private (string Dir, int Part) _told;

    /// <summary>The full path of the part lines go to now, when it is another than the last call answered; null when it
    /// is the same, and before the first line.</summary>
    internal string? TakeNewPath()
    {
        if (!_hasPart || _told == (dir, _part)) return null;
        _told = (dir, _part);
        return Path.GetFullPath(PathOf(_part));
    }

    /// <summary>The folder the parts are in.</summary>
    internal string Dir => dir;

    /// <summary>Carry this launch's cx.log into <paramref name="to"/>, as a fresh part there behind that folder's own
    /// rotation, and write there from now on. A move that cannot open the new folder goes on in the old file.</summary>
    internal void MoveTo(string to)
    {
        if (_writeFailed || UserFolders.Same(to, dir)) return;
        if (!_hasPart && _pending.Count == 0)
        {
            dir = to;
            return;
        }
        ReleaseHandle();
        if (_writeFailed) return;
        string was = dir;
        int wasPart = _part;
        bool wasHasPart = _hasPart;
        bool wasHasId = _hasId;
        FileId wasId = _id;
        long wasWritten = _written;

        int? located = _hasPart ? LocatePart() : null;
        string? from = located != null ? PathOf(located.Value) : null;

        ResetPart();
        dir = to;
        try
        {
            if (from == null)
            {
                if (_pending.Count > 0)
                {
                    DrainPending();
                    ReleaseHandle();
                }
                return;
            }
            using var launch = new FileStream(from, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            if (!Open(out _))
            {
                dir = was;
                _hasPart = wasHasPart;
                _part = wasPart;
                _hasId = wasHasId;
                _id = wasId;
                _written = wasWritten;
                return;
            }
            _file!.Flush();
            launch.CopyTo(_file.BaseStream);
            _written = launch.Length;
            if (_pending.Count > 0) DrainPending();
            ReleaseHandle();
            launch.Dispose();
            File.Delete(from);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            ReleaseHandle();
            Console.Error.WriteLine($"[cx] {from ?? PathOf(0)}: could not move to {to}, the rest of the log goes on without it: {e.Message}");
        }
    }

    internal string PathOf(int part) => Path.Combine(dir, part == 0 ? "cx.log" : $"cx.{part}.log");

    /// <summary>Append a line, rolling first if it would take the part past the cap. The first line of a launch opens a
    /// fresh file. Transient sharing violations while an external reader copies or zips the file buffer the line until
    /// the lock clears; other open failures retry on the next line while lines reach stderr.</summary>
    internal void Write(string line)
    {
        if (_writeFailed) return;
        string ready = FitToCap(line, out int bytes);
        if (_pending.Count > 0)
        {
            DrainPending();
            if (_pending.Count > 0)
            {
                EnqueuePending(ready, bytes);
                return;
            }
        }
        if (!TryWriteDirect(ready, bytes, out bool busy) && busy)
            EnqueuePending(ready, bytes);
    }

    /// <summary>A saved copy's full path, or why there is none.</summary>
    internal readonly record struct Saved(string? Path, string? Why);

    /// <summary>Copy cx.log as it stands to <see cref="ReportName"/> beside it, written under a temporary name and
    /// renamed over the last copy, so a browser never picks up half a file.</summary>
    internal Saved SaveReport()
    {
        if (_pending.Count > 0) DrainPending();
        ReleaseHandle();
        if (!_hasPart && _pending.Count == 0) return new(null, "cx.log holds no lines this launch could write");
        string to = Path.GetFullPath(Path.Combine(dir, ReportName)), part = to + ".part";
        try
        {
            int? located = _hasPart ? LocatePart() : null;
            if (located == null && _pending.Count == 0)
                return new(null, "cx.log holds no lines this launch could write");
            using (var copy = new FileStream(part, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                if (located != null)
                {
                    using var from = new FileStream(PathOf(located.Value), FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                    from.CopyTo(copy);
                }
                if (_pending.Count > 0)
                {
                    using var w = new StreamWriter(copy, new UTF8Encoding(false), leaveOpen: true) { NewLine = "\n" };
                    if (_droppedPending > 0)
                        w.WriteLine($"[cx] log file was busy; {_droppedPending} earlier line(s) dropped");
                    foreach (var item in _pending)
                        w.WriteLine(item.Line);
                }
            }
            File.Move(part, to, overwrite: true);
            return new(to, null);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            try { File.Delete(part); }
            catch (Exception d) when (d is IOException or UnauthorizedAccessException) { }
            return new(null, e.Message);
        }
    }

    /// <summary>Flush buffered lines and close the OS file handle while keeping the current part active for the next
    /// batch, so external tools on Windows can freely copy, zip, or read cx.log between batches.</summary>
    internal void Flush()
    {
        if (_pending.Count > 0) DrainPending();
        ReleaseHandle();
    }

    internal void Close()
    {
        if (_pending.Count > 0) DrainPending();
        ReleaseHandle();
        ResetPart();
        ClearPending();
    }

    internal static bool IsSharingViolation(IOException e)
    {
        int hr = e.HResult;
        if (hr == HrSharingViolation || hr == HrLockViolation) return true;
        if (!OperatingSystem.IsWindows() && hr == LinuxEAgain) return true;
        return false;
    }

    private string FitToCap(string line, out int bytes)
    {
        bytes = Encoding.UTF8.GetByteCount(line) + 1;
        if (bytes <= cap) return line;
        byte[] utf8 = Encoding.UTF8.GetBytes(line);
        int max = cap > 1 ? (int)Math.Min(cap - 1, int.MaxValue) : 0;
        int cut;
        unsafe
        {
            fixed (byte* p = utf8)
                cut = checked((int)cxrs_log_utf8_trunc_len(p, (nuint)utf8.Length, (nuint)max));
            fixed (byte* p = utf8)
                line = cut > 0 ? Encoding.UTF8.GetString(p, cut) : "";
        }
        bytes = cut + 1;
        return line;
    }

    private bool TryWriteDirect(string line, int bytes, out bool busy)
    {
        busy = false;
        if (_writeFailed) return false;
        if (_hasPart && _written + bytes > cap) EndPart();
        if (_file == null)
        {
            bool ok = _hasPart ? Reopen(out busy) : Open(out busy);
            if (!ok) return false;
        }
        try
        {
            _file!.WriteLine(line);
            _written += bytes;
            return true;
        }
        catch (IOException e)
        {
            WriteFailed(e);
            return false;
        }
    }

    private void EnqueuePending(string line, int bytes)
    {
        long limit = PendingCap;
        while (_pending.Count > 0 && _pendingBytes + bytes > limit)
        {
            var dropped = _pending.Dequeue();
            _pendingBytes -= dropped.Bytes;
            _droppedPending++;
        }
        if (bytes <= limit)
        {
            _pending.Enqueue((line, bytes));
            _pendingBytes += bytes;
        }
        else
        {
            _droppedPending++;
        }
    }

    private void DrainPending()
    {
        while (_droppedPending > 0)
        {
            string note = FitToCap($"[cx] log file was busy; {_droppedPending} earlier line(s) dropped", out int noteBytes);
            if (!TryWriteDirect(note, noteBytes, out bool busy))
            {
                if (!busy) ClearPending();
                return;
            }
            _droppedPending = 0;
        }
        while (_pending.Count > 0)
        {
            var head = _pending.Peek();
            if (!TryWriteDirect(head.Line, head.Bytes, out bool busy))
            {
                if (!busy) ClearPending();
                return;
            }
            _pending.Dequeue();
            _pendingBytes -= head.Bytes;
        }
    }

    private void ClearPending()
    {
        _pending.Clear();
        _pendingBytes = 0;
        _droppedPending = 0;
    }

    private void ReleaseHandle()
    {
        if (_file == null) return;
        StreamWriter f = _file;
        _file = null;
        try
        {
            f.Flush();
            f.Dispose();
        }
        catch (IOException e)
        {
            SafeCloseWriter(f);
            WriteFailed(e);
        }
    }

    private void EndPart()
    {
        ReleaseHandle();
        ResetPart();
    }

    private void ResetPart()
    {
        _hasPart = false;
        _part = 0;
        _hasId = false;
        _id = default;
        _written = 0;
    }

    private static void SafeCloseWriter(StreamWriter? f)
    {
        if (f == null) return;
        try { f.Dispose(); }
        catch (IOException)
        {
            try { f.BaseStream.Dispose(); }
            catch (IOException) { }
        }
    }

    /// <summary>A write that failed ends the file for this session: rolling on it would push older parts out, one for each
    /// failed write, on a full disk.</summary>
    private void WriteFailed(IOException e)
    {
        StreamWriter? f = _file;
        _file = null;
        SafeCloseWriter(f);
        _writeFailed = true;
        ClearPending();
        Console.Error.WriteLine($"[cx] {PathOf(0)}: write failed, the log goes to stderr only from here: {e.Message}");
    }

    private bool Open(out bool busy)
    {
        busy = false;
        try
        {
            Directory.CreateDirectory(dir);
            if (File.Exists(PathOf(0))) Shift();
            // CreateNew: a second client that got here first keeps its file to itself; this one retries on the next line.
            FileStream fs = OpenFileStream(PathOf(0), FileMode.CreateNew);
            try
            {
                _hasId = TryGetHandleId(fs, out _id);
                _file = WrapWriter(fs);
            }
            catch
            {
                fs.Dispose();
                throw;
            }
            _hasPart = true;
            _part = 0;
            _written = 0;
            _saidOpenFailed = false;
            return true;
        }
        catch (IOException e) when (IsSharingViolation(e))
        {
            busy = true;
            return false;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            if (!_saidOpenFailed) Console.Error.WriteLine($"[cx] {PathOf(0)}: cannot start a new part, retrying on the next line: {e.Message}");
            _saidOpenFailed = true;
            return false;
        }
    }

    private bool Reopen(out bool busy)
    {
        busy = false;
        for (int attempt = 0; attempt < ReopenAttempts; attempt++)
        {
            int? located = LocatePart();
            if (located == null)
            {
                // Our part was deleted, moved out of the logs folder, or rotated past MaxParts: start fresh.
                ResetPart();
                return Open(out busy);
            }
            int part = located.Value;
            string path = PathOf(part);
            FileStream? fs = null;
            try
            {
                fs = OpenFileStream(path, FileMode.Open);
                if (_hasId && (!TryGetHandleId(fs, out FileId opened) || opened != _id))
                {
                    fs.Dispose();
                    fs = null;
                    continue;
                }
                fs.Seek(0, SeekOrigin.End);
                _file = WrapWriter(fs);
                fs = null;
                _part = part;
                _saidOpenFailed = false;
                return true;
            }
            catch (FileNotFoundException)
            {
                fs?.Dispose();
                continue;
            }
            catch (IOException e) when (IsSharingViolation(e))
            {
                fs?.Dispose();
                busy = true;
                return false;
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                fs?.Dispose();
                if (!_saidOpenFailed) Console.Error.WriteLine($"[cx] {path}: cannot reopen part, retrying on the next line: {e.Message}");
                _saidOpenFailed = true;
                return false;
            }
        }
        busy = true;
        return false;
    }

    private int? LocatePart()
    {
        if (!_hasPart) return null;
        if (!_hasId) return File.Exists(PathOf(_part)) ? _part : null;
        if (TryGetPathId(PathOf(_part), out FileId cur) && cur == _id) return _part;
        for (int p = 0; p < MaxParts; p++)
        {
            if (p == _part) continue;
            if (TryGetPathId(PathOf(p), out FileId id) && id == _id) return p;
        }
        return null;
    }

    /// <summary>Open a part with <see cref="FileAccess.ReadWrite"/> (includes <c>FILE_READ_ATTRIBUTES</c> on Windows so
    /// handle identity queries succeed) and broad sharing while the short write batch is in flight.</summary>
    private FileStream OpenFileStream(string path, FileMode mode) =>
        OpenStream != null
            ? OpenStream(path, mode)
            : new FileStream(path, mode, FileAccess.ReadWrite, FileShare.ReadWrite | FileShare.Delete);

    private static StreamWriter WrapWriter(FileStream fs) =>
        new(fs, new UTF8Encoding(false)) { NewLine = "\n" };

    private static unsafe bool TryGetPathId(string path, out FileId id)
    {
        int maxBytes = Encoding.UTF8.GetMaxByteCount(path.Length);
        ulong vol = 0, idx = 0;
        byte ok;
        if (maxBytes <= 512)
        {
            Span<byte> buf = stackalloc byte[512];
            int len = Encoding.UTF8.GetBytes(path.AsSpan(), buf);
            fixed (byte* p = buf)
                ok = cxrs_fs_file_id_path(p, (nuint)len, &vol, &idx);
        }
        else
        {
            byte[] utf8 = Encoding.UTF8.GetBytes(path);
            fixed (byte* p = utf8)
                ok = cxrs_fs_file_id_path(p, (nuint)utf8.Length, &vol, &idx);
        }
        id = ok != 0 ? new FileId(vol, idx) : default;
        return ok != 0;
    }

    private static unsafe bool TryGetHandleId(FileStream fs, out FileId id)
    {
        var h = fs.SafeFileHandle;
        bool added = false;
        try
        {
            h.DangerousAddRef(ref added);
            ulong vol = 0, idx = 0;
            byte ok = cxrs_fs_file_id_handle(h.DangerousGetHandle(), &vol, &idx);
            id = ok != 0 ? new FileId(vol, idx) : default;
            return ok != 0;
        }
        finally
        {
            if (added) h.DangerousRelease();
        }
    }

    /// <summary>Free the cx.log name. Only the parts below the first free number move, so a retry after a failed move
    /// pushes nothing further along and deletes nothing more.</summary>
    private void Shift()
    {
        int free = 1;
        while (free < MaxParts - 1 && File.Exists(PathOf(free))) free++;
        File.Delete(PathOf(free));
        for (int part = free; part >= 1; part--) File.Move(PathOf(part - 1), PathOf(part));
        KeepTail(PathOf(1));
    }

    /// <summary>Cut a part an older build grew past the cap down to its last whole lines within the cap: the end of a log
    /// is where a crash is.</summary>
    private void KeepTail(string path)
    {
        if (new FileInfo(path).Length <= cap) return;
        using var f = new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.ReadWrite | FileShare.Delete);
        if (f.Length <= cap) return;
        // One byte before the window: a newline there means the window already starts on a whole line.
        var tail = new byte[cap + 1];
        f.Seek(-tail.Length, SeekOrigin.End);
        f.ReadExactly(tail);
        int start;
        unsafe
        {
            fixed (byte* p = tail)
                start = checked((int)cxrs_log_keep_tail_start(p, (nuint)tail.Length));
        }
        f.SetLength(0);
        f.Write(tail, start, tail.Length - start);
    }
}
