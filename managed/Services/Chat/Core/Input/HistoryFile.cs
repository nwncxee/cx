using System.Text;
using System.Threading;
using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>The sent-line history on disk (<c>chat.histsave</c>): <see cref="FileName"/> beside <c>cx.cfg</c>, one
/// entry per line, oldest first, with backslash and line breaks escaped so a pasted multi-line entry stays one
/// line. Cold: read once at init, written off the input thread after a send, deleted when the knob turns off.</summary>
public static class HistoryFile
{
    public const string FileName = "cx-chat-history.txt";

    private sealed class HistoryState
    {
        public readonly object Gate = new();
        /// <summary>Monotonic save/delete generation: invalidates any earlier queued save once a newer save or a
        /// <see cref="Delete"/> has superseded it.</summary>
        public long Gen;
    }

    private static readonly HistoryState _s = new();

    /// <summary>The file beside <paramref name="cfgPath"/>, or "" when there is no settings file path.</summary>
    public static string PathBeside(string cfgPath)
        => cfgPath.Length == 0 ? "" : Path.Combine(Path.GetDirectoryName(cfgPath) ?? "", FileName);

    public static string Encode(string line)
        => line.Replace("\\", "\\\\").Replace("\r", "\\r").Replace("\n", "\\n");

    public static string Decode(string line)
    {
        if (line.IndexOf('\\') < 0) return line;
        var sb = new StringBuilder(line.Length);
        for (int i = 0; i < line.Length; i++)
        {
            char c = line[i];
            if (c != '\\' || i + 1 >= line.Length) { sb.Append(c); continue; }
            char n = line[++i];
            sb.Append(n switch { 'n' => '\n', 'r' => '\r', _ => n });
        }
        return sb.ToString();
    }

    /// <summary>The saved entries, or none when the file is missing or unreadable.</summary>
    public static string[] Load(string path, ExtenderLog? log)
    {
        if (path.Length == 0 || !File.Exists(path)) return Array.Empty<string>();
        try
        {
            lock (_s.Gate)
            {
                string[] raw = File.ReadAllLines(path, Encoding.UTF8);
                for (int i = 0; i < raw.Length; i++) raw[i] = Decode(raw[i]);
                return raw;
            }
        }
        catch (Exception e) { log?.Info($"[chat] history: {path} unreadable, starting empty ({e.Message})"); return Array.Empty<string>(); }
    }

    /// <summary>Write <paramref name="lines"/> on a pool thread: a temp file renamed over the old one, serialized
    /// so two quick sends can't interleave and skipped if a later save or <see cref="Delete"/> superseded it.</summary>
    public static void SaveAsync(string path, IReadOnlyList<string> lines, ExtenderLog? log)
    {
        if (path.Length == 0) return;
        long gen = Interlocked.Increment(ref _s.Gen);
        string[] snap = new string[lines.Count];
        for (int i = 0; i < snap.Length; i++) snap[i] = Encode(lines[i]);
        ThreadPool.QueueUserWorkItem(_ => WriteSnapshot(path, snap, gen, log));
    }

    internal static void WriteSnapshot(string path, string[] snap, long gen, ExtenderLog? log)
    {
        try
        {
            lock (_s.Gate)
            {
                if (gen != Volatile.Read(ref _s.Gen)) return;
                PrivateFile.WriteAllLinesAtomic(path, snap);
            }
        }
        catch (Exception e) { log?.Info($"[chat] history: could not write {path} ({e.Message})"); }
    }

    public static void Delete(string path, ExtenderLog? log)
    {
        if (path.Length == 0) return;
        try
        {
            lock (_s.Gate)
            {
                Interlocked.Increment(ref _s.Gen);
                File.Delete(path);
            }
        }
        catch (Exception e) { log?.Info($"[chat] history: could not delete {path} ({e.Message})"); }
    }

    /// <summary>Off-device proof that escaping round-trips every character a chat line can carry, and that a
    /// pre-delete or superseded snapshot cannot resurrect or overwrite a deleted/newer history file.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string[] lines = { "*nods*", "a\\b", "two\nlines", "cr\r\nlf", "trailing\\", "\\n literal", "" };
        foreach (string l in lines)
        {
            string e = Encode(l);
            check.Expect(e.IndexOf('\n') < 0 && e.IndexOf('\r') < 0, $"encoded \"{e}\" is one line");
            check.Expect(Decode(e) == l, $"\"{e}\" decodes back");
        }
        check.Expect(PathBeside(Path.Combine("nwn", "cx.cfg")) == Path.Combine("nwn", FileName) && PathBeside("") == "", "the file sits beside cx.cfg");

        string dir = Path.Combine(Path.GetTempPath(), $"cx-hist-check-{Environment.ProcessId}-{Environment.TickCount64}");
        string file = Path.Combine(dir, FileName);
        try
        {
            Directory.CreateDirectory(dir);
            long staleGen = Interlocked.Increment(ref _s.Gen);
            WriteSnapshot(file, new[] { Encode("first line") }, staleGen, log);
            check.Expect(File.Exists(file), "initial snapshot writes the history file");

            // A snapshot captured before Delete runs after Delete: must not resurrect the deleted file.
            long preDeleteGen = Interlocked.Increment(ref _s.Gen);
            Delete(file, log);
            WriteSnapshot(file, new[] { Encode("/chat histsave 0") }, preDeleteGen, log);
            check.Expect(!File.Exists(file), "a snapshot queued before Delete does not resurrect the history file");

            // A newer snapshot after Delete writes, and an earlier snapshot does not overwrite it.
            long reenableOld = Interlocked.Increment(ref _s.Gen);
            long reenableNew = Interlocked.Increment(ref _s.Gen);
            WriteSnapshot(file, new[] { Encode("newer") }, reenableNew, log);
            WriteSnapshot(file, new[] { Encode("older") }, reenableOld, log);
            string[] loaded = Load(file, log);
            check.Expect(loaded.Length == 1 && loaded[0] == "newer", "a superseded snapshot does not overwrite a newer save");
        }
        finally
        {
            try { if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true); } catch { }
        }
        log.Info(check.Ok ? "HistoryFile.SelfCheck PASS" : "HistoryFile.SelfCheck had FAILURES");
    }
}
