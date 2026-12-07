using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Threading;

namespace CX.Framework;

/// <summary>Atomic, owner-only (<c>0600</c> on Unix) file writes for user-private CX files such as
/// <c>cx-hotkeys.cfg</c> and <c>cx-chat-history.txt</c>.</summary>
public static class PrivateFile
{
    private sealed class WriteState { public int Seq; }
    private static readonly WriteState _s = new();
    private static readonly UTF8Encoding Utf8NoBom = new(encoderShouldEmitUTF8Identifier: false);

    /// <summary>Write <paramref name="content"/> atomically to <paramref name="path"/> through a newly created
    /// (<c>FileMode.CreateNew</c>) owner-only temp file beside it, then rename into place.</summary>
    public static void WriteAllTextAtomic(string path, string content)
        => WriteAtomic(path, writer => writer.Write(content));

    /// <summary>Write <paramref name="lines"/> atomically to <paramref name="path"/> through a newly created
    /// (<c>FileMode.CreateNew</c>) owner-only temp file beside it, then rename into place.</summary>
    public static void WriteAllLinesAtomic(string path, IReadOnlyList<string> lines)
        => WriteAtomic(path, writer =>
        {
            for (int i = 0; i < lines.Count; i++) writer.WriteLine(lines[i]);
        });

    private static void WriteAtomic(string path, Action<StreamWriter> write)
    {
        string? dir = Path.GetDirectoryName(path);
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        int seq = Interlocked.Increment(ref _s.Seq);
        string tmp = $"{path}.{Environment.ProcessId}.{seq}.tmp";
        var opts = new FileStreamOptions
        {
            Mode = FileMode.CreateNew,
            Access = FileAccess.Write,
            Share = FileShare.None,
        };
        if (!OperatingSystem.IsWindows())
            opts.UnixCreateMode = UnixFileMode.UserRead | UnixFileMode.UserWrite;
        try
        {
            using (var fs = new FileStream(tmp, opts))
            using (var sw = new StreamWriter(fs, Utf8NoBom))
                write(sw);
            File.Move(tmp, path, overwrite: true);
        }
        catch
        {
            try { File.Delete(tmp); } catch { }
            throw;
        }
    }
}
