namespace CX.Framework;

/// <summary>The edges of <see cref="LogParts"/> the approved examples leave out, in a folder of the check's own. Oracle:
/// the literals written here and the files' own bytes.</summary>
internal static class LogPartsEdges
{
    private const int TestCap = 100;

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string d = Path.Combine(Path.GetTempPath(), $"cx-logparts-edges-{Environment.ProcessId}");
        string? Read(string name) => File.Exists(Path.Combine(d, name)) ? File.ReadAllText(Path.Combine(d, name)) : null;
        void Fresh()
        {
            if (Directory.Exists(d)) Directory.Delete(d, recursive: true);
            Directory.CreateDirectory(d);
        }
        void Launch(params string[] lines)
        {
            var p = new LogParts(d, TestCap);
            foreach (string l in lines) p.Write(l);
            p.Close();
        }
        try
        {
            foreach (string wide in new[] { "x", "€", "\U0001F600" })
            {
                Fresh();
                Launch(string.Concat(Enumerable.Repeat(wide, 500)));
                string? kept = Read("cx.log");
                check.Expect(new FileInfo(Path.Combine(d, "cx.log")).Length is > TestCap - 5 and <= TestCap, $"a line longer than the cap keeps what fits: {wide}");
                check.Expect(kept != null && !kept.Contains('�'), $"a cut never splits a character: {wide}");
            }

            Fresh();
            Launch(new string('x', 500), "");
            check.Expect(Read("cx.log") == "\n" && Read("cx.1.log")?.Length == TestCap, "a cut line counts its newline, so an empty line after it rolls");

            Fresh();
            string full = new('f', TestCap - 1);
            Launch(full, full);
            check.Expect(Read("cx.1.log") == full + "\n" && Read("cx.log") == full + "\n", "a line of exactly the cap fits, and a part exactly at the cap rolls whole");

            Fresh();
            File.WriteAllText(Path.Combine(d, "cx.log"), new string('n', 150) + new string('m', TestCap));
            Launch("now");
            check.Expect(Read("cx.1.log") == new string('m', TestCap), "an over-cap log with no line break keeps exactly its last bytes");

            Fresh();
            File.WriteAllText(Path.Combine(d, "cx.log"), "last\n");
            File.WriteAllText(Path.Combine(d, "cx.2.log"), "older\n");
            string block = Path.Combine(d, "cx.1.log");
            Directory.CreateDirectory(block);
            var blocked = new LogParts(d, TestCap);
            blocked.Write("to stderr");
            blocked.Write("to stderr");
            check.Expect(Read("cx.log") == "last\n" && Read("cx.2.log") == "older\n", "a move that fails loses nothing, however often it is retried");
            Directory.Delete(block);
            blocked.Write("now");
            blocked.Close();
            check.Expect(Read("cx.log") == "now\n" && Read("cx.1.log") == "last\n" && Read("cx.2.log") == "older\n", "the next line after a failed move rotates");

            // Handle released after Flush: exclusive reader, File.Copy, and external move all work between flushes.
            Fresh();
            var shared = new LogParts(d, TestCap);
            shared.Write("one");
            shared.Flush();
            check.Expect(!shared.IsHandleOpen, "Flush closes the OS handle so external tools never see a held write lock");
            string cxPath = Path.Combine(d, "cx.log");
            string copiedPath = Path.Combine(d, "copied.log");
            using (var excl = new FileStream(cxPath, FileMode.Open, FileAccess.Read, FileShare.None))
                check.Expect(new StreamReader(excl).ReadToEnd() == "one\n", "an exclusive reader opens cx.log cleanly after Flush");
            File.Copy(cxPath, copiedPath);
            check.Expect(File.ReadAllText(copiedPath) == "one\n", "File.Copy copies cx.log cleanly after Flush");
            shared.Write("two");
            shared.Flush();
            check.Expect(!shared.IsHandleOpen && Read("cx.log") == "one\ntwo\n", "subsequent writes reopen and append cleanly");

            // External move/delete of cx.log while running starts a fresh cx.log on the next write.
            string movedAway = Path.Combine(d, "moved-away.log");
            File.Move(cxPath, movedAway);
            shared.Write("fresh");
            shared.Flush();
            check.Expect(File.ReadAllText(movedAway) == "one\ntwo\n" && Read("cx.log") == "fresh\n",
                "moving cx.log out of the folder succeeds and the next write starts a fresh cx.log");
            shared.Close();

            // Three concurrent clients rotating while closing handles on every Flush keep their own files via OS identity.
            Fresh();
            var c1 = new LogParts(d, TestCap);
            c1.Write("a1"); c1.Flush();
            var c2 = new LogParts(d, TestCap);
            c2.Write("b1"); c2.Flush();
            var c3 = new LogParts(d, TestCap);
            c3.Write("c1"); c3.Flush();
            c1.Write("a2"); c1.Flush();
            c2.Write("b2"); c2.Flush();
            c3.Write("c2"); c3.Flush();
            check.Expect(!c1.IsHandleOpen && !c2.IsHandleOpen && !c3.IsHandleOpen, "all concurrent clients release their handles on Flush");
            check.Expect(Read("cx.2.log") == "a1\na2\n" && Read("cx.1.log") == "b1\nb2\n" && Read("cx.log") == "c1\nc2\n",
                $"three clients relocate their own shifted parts: cx.2={Read("cx.2.log")} cx.1={Read("cx.1.log")} cx={Read("cx.log")}");
            c1.Close(); c2.Close(); c3.Close();

            // A Rust panic writes into the file by its path, so each change of it is told once.
            Fresh();
            var told = new LogParts(d, TestCap);
            string first = Path.Combine(d, "cx.log"), moved = Path.Combine(d, "moved", "cx.log");
            check.Expect(told.TakeNewPath() == null, "no path before the first line, when cx.log is the last launch's");
            told.Write("one"); told.Flush();
            check.Expect(told.TakeNewPath() == first && told.TakeNewPath() == null, "the first line's path is told once");
            var other = new LogParts(d, TestCap);
            other.Write("another client"); other.Close();
            told.Write("two"); told.Flush();
            check.Expect(told.TakeNewPath() == Path.Combine(d, "cx.1.log"), "a part another client shifted is told under its new name");
            told.MoveTo(Path.Combine(d, "moved"));
            check.Expect(told.TakeNewPath() == moved, "a move to another folder is told");
            told.Close();

            // Transient Win32 sharing violation (e.g. Explorer/7-Zip reading without FILE_SHARE_WRITE) buffers lines and
            // flushes them in order once the lock clears, without killing the logger.
            Fresh();
            var retry = new LogParts(d, TestCap);
            retry.Write("pre");
            retry.Flush();
            bool lockHeld = true;
            retry.OpenStream = (path, mode) =>
            {
                if (lockHeld) throw new IOException("The process cannot access the file because it is being used by another process.", unchecked((int)0x80070020)); // not-an-offset: Win32 ERROR_SHARING_VIOLATION
                return new FileStream(path, mode, FileAccess.ReadWrite, FileShare.ReadWrite | FileShare.Delete);
            };
            retry.Write("during-1");
            retry.Write("during-2");
            retry.Flush();
            check.Expect(retry.PendingCount == 2 && !retry.IsHandleOpen && Read("cx.log") == "pre\n",
                "sharing violation buffers lines without mutating the locked file");
            LogParts.Saved snap = retry.SaveReport();
            check.Expect(snap.Path != null && File.ReadAllText(snap.Path) == "pre\nduring-1\nduring-2\n",
                "SaveReport includes pending lines while cx.log is locked for write");
            lockHeld = false;
            retry.Flush();
            check.Expect(retry.PendingCount == 0 && !retry.IsHandleOpen && Read("cx.log") == "pre\nduring-1\nduring-2\n",
                "releasing the lock drains all buffered lines in order and closes the handle");
            retry.Write("post");
            retry.Flush();
            check.Expect(Read("cx.log") == "pre\nduring-1\nduring-2\npost\n",
                "writes after a transient sharing violation keep appending normally");

            // Pending buffer stays bounded under prolonged lock and notes dropped earlier lines on recovery.
            retry.PendingCap = 30;
            lockHeld = true;
            retry.Write("oldest-line-123456");
            retry.Write("middle-line-123456");
            retry.Write("newest");
            retry.Flush();
            check.Expect(retry.PendingCount == 2, $"pending buffer drops oldest to stay under cap (got {retry.PendingCount})");
            lockHeld = false;
            retry.Flush();
            string allParts = (Read("cx.1.log") ?? "") + (Read("cx.log") ?? "");
            check.Expect(retry.PendingCount == 0
                         && allParts.Contains("1 earlier line(s) dropped", StringComparison.Ordinal)
                         && allParts.Contains("middle-line-123456\nnewest\n", StringComparison.Ordinal)
                         && !allParts.Contains("oldest-line-123456", StringComparison.Ordinal),
                $"prolonged lock drops oldest, logs drop count, and preserves newest: {allParts}");
            retry.Close();
        }
        finally
        {
            try { Directory.Delete(d, recursive: true); }
            catch (IOException) { }
        }
        if (check.Ok) log.Info("LogPartsEdges.SelfCheck: passed");
        return check.Ok;
    }
}
