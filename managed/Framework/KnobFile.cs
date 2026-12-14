using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Threading;

namespace CX.Framework;

/// <summary>
/// The one <c>cx.cfg</c> writer. Every set arms a trailing debounce; when it fires, a pool thread walks the
/// registry, writes <c>cx.cfg.tmp</c> beside <see cref="Settings.Path"/> and renames it over the file. Content:
/// the fixed header, then off-default declared keys, every <see cref="KnobBag"/> pair and any key no declaration
/// claims, one alphabetical list. Last writer wins; the render thread never comes here.
/// </summary>
public static class KnobFile
{
    /// <summary>Trailing debounce: a slider drag is one write, after it stops.</summary>
    public const int DebounceMs = 1000;
    /// <summary>The header. No <c>=</c> in it: <see cref="ConfigFile.ForEachPair"/> would read one as a key.</summary>
    public const string Header = "# cx.cfg -- written by CX; comments are not preserved; edit with the client closed";

    private const int WriteRetryAttempts = 3, WriteRetryDelayMs = 50;

    /// <summary>Pending dirty flag and serialized write coordination shared between the debounce alarm and <see cref="Flush"/>.</summary>
    internal sealed class WriteCoordinator
    {
        private readonly ClockSlot _clk;
        private readonly object _lock = new();
        private readonly Action<bool> _write;
        private int _dirty;

        public WriteCoordinator(Action<bool> write)
        {
            _write = write;
            _clk = new ClockSlot(OnAlarm);
        }

        public string ClockName => _clk.Name;
        public bool Dirty => Volatile.Read(ref _dirty) != 0;

        public Clock UseClock(Clock clock) => _clk.Use(clock);

        public void Schedule(int delayMs)
        {
            Interlocked.Exchange(ref _dirty, 1);
            _clk.Alarm.Set(delayMs);
        }

        public void Flush()
        {
            if (Volatile.Read(ref _dirty) == 0) return;
            _clk.Alarm.Cancel();
            lock (_lock)
            {
                if (Interlocked.Exchange(ref _dirty, 0) == 0) return;
                _write(false);
            }
        }

        private void OnAlarm()
        {
            lock (_lock)
            {
                if (Interlocked.Exchange(ref _dirty, 0) == 0) return;
                _write(true);
            }
        }
    }

    private sealed class WriterState
    {
        public readonly BootWriteHold Hold = new();
        public readonly WriteCoordinator Coord = new(WriteCore);
        public int Writes;
        public int Fires;
        public int WriteFailedNotified;
        public string? LastWriteError;
    }

    private static readonly WriterState _state = new();

    /// <summary>Writes so far; the "count it" for a slider drag.</summary>
    public static int Writes => Volatile.Read(ref _state.Writes);

    /// <summary>Debounces that fired, counted before the write itself: an arm that reached the timer shows here
    /// even where the write then stands down.</summary>
    public static int Fires => Volatile.Read(ref _state.Fires);

    /// <summary>True until <see cref="BootEnded"/>.</summary>
    public static bool Holding => _state.Hold.Holding;

    /// <summary>Arms the boot hold dropped: a boot set is nobody's choice, so the file keeps what it was read
    /// from.</summary>
    public static int HeldArms => _state.Hold.HeldArms;

    /// <summary>Last write failure message, or null when the most recent write succeeded.</summary>
    public static string? LastWriteError => Volatile.Read(ref _state.LastWriteError);

    /// <summary>Restart the debounce. Cold: called once per set on the setter's thread. Held during boot and self-checks.</summary>
    public static void Arm()
    {
        if (_state.Hold.Arm() && !SelfCheckGuard.Active) _state.Coord.Schedule(DebounceMs);
    }

    /// <summary>Synchronously write any pending debounced changes now (called at client exit so edits within
    /// <see cref="DebounceMs"/> of quitting are not dropped). No-op during boot, self-checks, or when clean.</summary>
    public static void Flush()
    {
        if (_state.Hold.Holding || SelfCheckGuard.Active) return;
        _state.Coord.Flush();
    }

    /// <summary>What cx.log calls the clock the debounce runs on.</summary>
    public static string ClockName => _state.Coord.ClockName;

    /// <summary>Runs the debounce on <paramref name="clock"/> and returns the clock it ran on: a self-check steps its
    /// own and puts the old one back.</summary>
    internal static Clock UseClock(Clock clock) => _state.Coord.UseClock(clock);

    /// <summary>A first run has no text to keep: the one arm that outlives the boot hold.</summary>
    public static void ArmFirstRun() => _state.Hold.ArmFirstRun();

    /// <summary>Boot is over: name what the hold dropped, then honour a first run's missing file. Idempotent.</summary>
    public static void BootEnded(ExtenderLog? log)
    {
        if (!_state.Hold.Holding) return;
        bool firstRun = _state.Hold.End();
        log?.Info($"settings: boot held {_state.Hold.HeldArms} write arm(s) -- {Settings.Path} left as read");
        if (firstRun) Arm();
    }

    /// <summary>The file's text from the live registry and the loaded unknown keys.</summary>
    public static string Compose() => Compose(out _);

    private static string Compose(out int keys)
    {
        var declared = new List<string>();
        var offDefault = new List<(string Key, string Value)>();
        var bagPrefixes = new List<string>();
        var bagPairs = new List<(string Key, string Value)>();
        foreach (KnobGroup g in KnobGroup.All)
        {
            foreach (Knob k in g.Knobs)
            {
                if (k.SessionOnly) declared.Add(k.Key);   // an older build's saved line goes at this write
                if (!k.Persisted) continue;
                declared.Add(k.Key);
                if (!k.StoredIsDefault) offDefault.Add((k.Key, k.FormatStored()));
            }
            foreach (KnobBag b in g.Bags)
            {
                bagPrefixes.Add(b.KeyPrefix);
                foreach (var kv in b.Pairs) bagPairs.Add((g.Name + "." + kv.Key, kv.Value));
            }
        }
        var settings = new List<(string Key, string Value)>();
        foreach (var kv in Settings.Pairs) settings.Add((kv.Key, kv.Value));
        return RustHost.KnobFileCompose(Header, declared, offDefault, bagPrefixes, bagPairs, settings, out keys);
    }

    private static bool Bagged(List<KnobBag> bags, string key)
    {
        for (int i = 0; i < bags.Count; i++) if (bags[i].Owns(key)) return true;
        return false;
    }

    /// <summary>Write <c>cx.cfg</c> via tmp + rename. Transient lock retries run only on the background timer thread
    /// (<paramref name="allowRetry"/> = true); quit flushes write once without sleeping. IO failures are logged
    /// loudly and surfaced once via <see cref="Notice.Show"/> so changes never vanish silently.</summary>
    private static void WriteCore(bool allowRetry)
    {
        Interlocked.Increment(ref _state.Fires);
        string path = Settings.Path;
        if (path.Length == 0) { KnobGroup.Log?.Info("settings: no file path latched -- write skipped"); return; }
        if (!EngineLink.InClient())
        { KnobGroup.Log?.Info($"settings: off-device -- {path} is the real user's, write skipped"); return; }
        string text;
        int keys;
        try { text = Compose(out keys); }
        catch (Exception e)
        {
            Volatile.Write(ref _state.LastWriteError, e.Message);
            KnobGroup.Log?.Always($"settings: compose of {path} failed: {e.Message}");
            return;
        }
        if (TryWriteAtomically(path, text, allowRetry, out string? error))
        {
            Volatile.Write(ref _state.LastWriteError, null);
            Interlocked.Exchange(ref _state.WriteFailedNotified, 0);
            int n = Interlocked.Increment(ref _state.Writes);
            KnobGroup.Log?.Info($"settings: wrote {path} (write #{n}, {keys} key(s))");
            return;
        }
        Volatile.Write(ref _state.LastWriteError, error);
        KnobGroup.Log?.Always($"settings: write of {path} failed: {error}");
        if (Interlocked.Exchange(ref _state.WriteFailedNotified, 1) == 0)
            Notice.Show(KnobGroup.Log, $"Could not save settings to {Path.GetFileName(path)} ({error}). Changes may not persist after restart.");
    }

    /// <summary>Write <paramref name="text"/> to <c>path.tmp</c> and atomically move it over <paramref name="path"/>,
    /// retrying transient Windows/AV locks when <paramref name="allowRetry"/> is true and cleaning up <c>.tmp</c> on error.</summary>
    internal static bool TryWriteAtomically(string path, string text, bool allowRetry, out string? error)
    {
        string? dir = Path.GetDirectoryName(path);
        string tmp = path + ".tmp";
        int attempts = allowRetry ? WriteRetryAttempts : 1;
        Exception? last = null;
        for (int attempt = 0; attempt < attempts; attempt++)
        {
            try
            {
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                File.WriteAllText(tmp, text);
                File.Move(tmp, path, overwrite: true);
                error = null;
                return true;
            }
            catch (Exception e) when (attempt + 1 < attempts && (e is IOException or UnauthorizedAccessException))
            {
                last = e;
                TryDeleteQuietly(tmp);
                BlockingWait.Sleep(WriteRetryDelayMs, "retry transient cx.cfg write lock on background timer thread");
            }
            catch (Exception e)
            {
                last = e;
                TryDeleteQuietly(tmp);
                break;
            }
        }
        error = last?.Message ?? "unknown I/O error";
        return false;
    }

    private static void TryDeleteQuietly(string path)
    {
        try { if (File.Exists(path)) File.Delete(path); }
        catch (Exception) { }
    }

    /// <summary>Off-device: the composed text carries the header, no declared-at-default key, and every
    /// unknown loaded key verbatim; flush cancels pending debounces without double-writing, and atomic writes
    /// report failures cleanly. Never writes the real user's file.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        string text = Compose();
        check.Expect(text.StartsWith(Header + "\n"), "the header comes first");
        check.Expect(!Header.Contains('='), "the header reads back as no key");
        var declared = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var bags = new List<KnobBag>();
        foreach (KnobGroup g in KnobGroup.All)
        {
            foreach (Knob k in g.Knobs)
            {
                if (k.Persisted) declared.Add(k.Key);
                check.Expect(k.StoredIsDefault == !text.Contains("\n" + k.Key + "=") || !k.Persisted, $"{k.Key}: present iff off-default");
            }
            foreach (KnobBag b in g.Bags)
            {
                bags.Add(b);
                foreach (var kv in b.Pairs)
                    check.Expect(text.Contains("\n" + g.Name + "." + kv.Key + "=" + kv.Value + "\n"), $"bag pair {kv.Key} written verbatim");
            }
        }
        foreach (var kv in Settings.Pairs)
            if (!declared.Contains(kv.Key) && !kv.Key.StartsWith('#') && !Bagged(bags, kv.Key))
                check.Expect(text.Contains("\n" + kv.Key + "=" + kv.Value + "\n"), $"unknown key {kv.Key} preserved verbatim");
        string[] lines = text.Split('\n', StringSplitOptions.RemoveEmptyEntries);
        for (int i = 2; i < lines.Length; i++)
            check.Expect(string.CompareOrdinal(lines[i - 1], lines[i]) <= 0, "keys are alphabetical");
        Flush();
        check.Expect(Writes == 0, "nothing wrote during boot (including Flush)");
        check.Expect(Fires == 0, "...and no debounce even fired");
        check.Expect(Holding, "the writer still holds at the end of boot");

        CheckCoordinatorAndAtomicWrite(check);

        log.Info(check.Ok ? "KnobFile.SelfCheck: passed" : "KnobFile.SelfCheck: FAILED");
    }

    private static void CheckCoordinatorAndAtomicWrite(Checker check)
    {
        int calls = 0;
        bool lastRetry = false;
        Clock clock = Clock.Stepped();
        var coord = new WriteCoordinator(retry => { calls++; lastRetry = retry; });
        coord.UseClock(clock);

        coord.Flush();
        check.Expect(calls == 0 && !coord.Dirty, "Flush when clean is a no-op");

        coord.Schedule(DebounceMs);
        check.Expect(coord.Dirty, "Schedule marks coordinator dirty");
        clock.Step(DebounceMs / 2);
        coord.Flush();
        check.Expect(calls == 1 && !lastRetry && !coord.Dirty, "Flush writes immediately without retry sleep and clears dirty");
        clock.Step(DebounceMs * 2);
        check.Expect(calls == 1, "Flush cancels the pending debounce so the timer does not double-write");
        coord.Flush();
        check.Expect(calls == 1, "a second Flush after writing is a no-op");

        coord.Schedule(DebounceMs);
        clock.Step(DebounceMs);
        check.Expect(calls == 2 && lastRetry && !coord.Dirty, "timer fire writes with retry enabled and clears dirty");
        coord.Flush();
        check.Expect(calls == 2, "Flush after a completed timer write is a no-op");

        string dir = Path.Combine(Path.GetTempPath(), $"cx-knobfile-check-{Environment.ProcessId}-{Guid.NewGuid():N}");
        try
        {
            string cfg = Path.Combine(dir, "cx.cfg");
            check.Expect(TryWriteAtomically(cfg, "a=1\n", allowRetry: false, out string? err1) && err1 == null
                         && File.ReadAllText(cfg) == "a=1\n" && !File.Exists(cfg + ".tmp"),
                "TryWriteAtomically creates target and leaves no .tmp behind");
            check.Expect(TryWriteAtomically(cfg, "a=2\n", allowRetry: false, out string? err2) && err2 == null
                         && File.ReadAllText(cfg) == "a=2\n" && !File.Exists(cfg + ".tmp"),
                "TryWriteAtomically overwrites existing target cleanly");
            string blocked = Path.Combine(dir, "blocked-dir");
            Directory.CreateDirectory(blocked);
            check.Expect(!TryWriteAtomically(blocked, "a=3\n", allowRetry: false, out string? err3)
                         && !string.IsNullOrEmpty(err3) && !File.Exists(blocked + ".tmp"),
                "TryWriteAtomically reports failure when target cannot be replaced and cleans up .tmp");
        }
        finally
        {
            try { if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true); }
            catch (Exception) { }
        }
    }
}
