using System;
using System.Collections.Generic;
using System.IO;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.ChatLog;

/// <summary>Off-device self-check suite for the dual-format chat log rotator, session scanner, search engine,
/// export/copy formatters, and virtualized <see cref="LogBrowserWindow"/>.</summary>
internal static class ChatLogSelfCheck
{
    public static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "ChatLogService.SelfCheck");
        string tempDir = Path.Combine(Path.GetTempPath(), "cx-chatlog-sc-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(tempDir);
        try
        {
            RustHost.ChatLogResetForTest();

            var cfg = new RustChatLogConfig
            {
                Enabled = 1,
                Layout = 0, // server
                Split = 0,  // session
                Combat = 1,
                Areas = 1,
                MaxMb = 512,
                KeepDays = 0,
                MaxTotalMb = 0,
            };
            RustHost.ChatLogConfigure(tempDir, "", cfg);

            var t0 = new RustChatLogStamp
            {
                Year = 2026,
                Month = 12,
                Day = 19,
                Weekday = 6, // Sat
                Hour = 14,
                Minute = 30,
                Second = 5,
                TzOffsetMin = 0,
            };
            var t1 = t0;
            t1.Second = 10;

            RustHost.ChatLogSessionBegin("TestRealm", "Lyra", t0);
            RustHost.ChatLogPushArea("Market Square", t0);
            RustHost.ChatLogPushLine(0x0001u, "Lyra: <c\xFF\x80\x40>Hello</c> tavern! This is a long roleplay emote describing how the lanterns flicker across the cobblestones while travelers whisper about the Secret plan unfolding near the eastern gate.", "Lyra", "", isSelf: true, portrait: "po_hu_f_01_t", t0);
            RustHost.ChatLogPushLine(0x0002u, "Lyra: [Tell] Secret plan", "Lyra", "Bram", isSelf: true, portrait: "", t0);
            RustHost.ChatLogPushLine(0x0002u, "Bram: [Tell] Copy that", "Bram", "", isSelf: false, portrait: "", t1);
            RustHost.ChatLogPushLine(0x0010u, "Lyra attacks Goblin: *hit*", "", "", isSelf: false, portrait: "", t1);
            RustHost.ChatLogSessionEnd(t1);

            uint flushed = RustHost.ChatLogFlushTick(forceAll: true);
            check.Expect(flushed >= 4, $"dual-write flush reports >=4 lines ({flushed})");

            string legacyDir = Path.Combine(tempDir, "chat", "legacy");
            string cxDir = Path.Combine(tempDir, "chat", "cx");
            string[] legacyFiles = Directory.Exists(legacyDir) ? Directory.GetFiles(legacyDir, "*.txt", SearchOption.AllDirectories) : Array.Empty<string>();
            string[] cxFiles = Directory.Exists(cxDir) ? Directory.GetFiles(cxDir, "*.txt", SearchOption.AllDirectories) : Array.Empty<string>();
            check.Expect(legacyFiles.Length == 1, $"legacy folder has 1 rotated file ({legacyFiles.Length})");
            check.Expect(cxFiles.Length == 1, $"cx folder has 1 rotated file ({cxFiles.Length})");

            if (legacyFiles.Length == 1)
            {
                string leg = File.ReadAllText(legacyFiles[0]);
                check.Expect(leg.Contains("[CHAT WINDOW TEXT] [Sat Dec 19 14:30:05]", StringComparison.Ordinal), "legacy line has exact NWN timestamp header");
                check.Expect(!leg.Contains("# ", StringComparison.Ordinal), "legacy file has no CX '#' header");
                check.Expect(!leg.Contains("[Area]", StringComparison.Ordinal), "legacy file omits [Area] dividers");
                check.Expect(!leg.Contains("[@", StringComparison.Ordinal), "legacy file omits portrait tokens");
                check.Expect(!leg.Contains("<c", StringComparison.Ordinal) && !leg.Contains("</c>", StringComparison.Ordinal), "legacy file strips Aurora color tokens");
                check.Expect(leg.Contains("Hello tavern!", StringComparison.Ordinal), "legacy file preserves visible text");
            }

            if (cxFiles.Length == 1)
            {
                string cx = File.ReadAllText(cxFiles[0]);
                check.Expect(cx.StartsWith("#", StringComparison.Ordinal), "cx file starts with '#' metadata header");
                check.Expect(cx.Contains("[Area]", StringComparison.Ordinal) && cx.Contains("Market Square", StringComparison.Ordinal), "cx file records [Area] divider");
                check.Expect(cx.Contains("[@po_hu_f_01_t]", StringComparison.Ordinal), "cx file records portrait resref token");
                check.Expect(cx.Contains("[Talk]", StringComparison.Ordinal), "cx file records [Talk]");
                check.Expect(cx.Contains("[Tell -> Bram]", StringComparison.Ordinal), "cx file records outbound tell recipient");
                check.Expect(cx.Contains("[Tell <- Bram]", StringComparison.Ordinal), "cx file records inbound tell sender");
                check.Expect(cx.Contains("[Combat]", StringComparison.Ordinal), "cx file records [Combat]");
            }

            // Second session for cross-session search hit badges.
            var t2 = t1;
            t2.Minute = 45;
            RustHost.ChatLogSessionBegin("TestRealm", "Lyra", t2);
            RustHost.ChatLogPushLine(0x0001u, "Lyra: tavern rumor", "Lyra", "", isSelf: true, t2);
            RustHost.ChatLogPushLine(0x0001u, "Lyra: quiet evening", "Lyra", "", isSelf: true, t2);
            RustHost.ChatLogSessionEnd(t2);
            _ = RustHost.ChatLogFlushTick(forceAll: true);

            // Scan & open archived session 1.
            _ = RustHost.ChatLogScanSessions();
            List<ChatLogSessionEntry> sessions = RustHost.ChatLogSessionsSnapshot();
            check.Expect(sessions.Count >= 3, $"scan finds Live + 2 archived sessions ({sessions.Count})");
            check.Expect(sessions.Count > 0 && sessions[0].IsLive, "first snapshot entry is pinned Live Session");

            ulong firstArchivedId = 0;
            bool sawFive = false, sawTwo = false;
            foreach (ChatLogSessionEntry e in sessions)
            {
                if (e.IsLive) continue;
                if (e.LineCount == 5) { sawFive = true; firstArchivedId = e.Id; }
                else if (e.LineCount == 2) sawTwo = true;
            }
            check.Expect(sawFive && sawTwo, "scan excludes CX header lines (session1=5, session2=2)");
            check.Expect(firstArchivedId != 0, "found first archived session id");
            _ = RustHost.ChatLogOpenSession(firstArchivedId);

            // Substring search (case-insensitive).
            _ = RustHost.ChatLogSetQuery("tavern", 0x07FFu, includeArea: true, speaker: "", caseSensitive: false, isRegex: false, filterMode: true, contextLines: 0, allSessions: false, out string err);
            check.Expect(err.Length == 0, "substring query has no error");
            _ = RustHost.ChatLogRunSearchStep();
            RustHost.ChatLogViewMeta(out uint rc, out uint mc, out _, out _, out _);
            check.Expect(mc == 1 && rc == 1, $"substring search finds 1 row (rows={rc}, matches={mc})");

            // Case-sensitive miss.
            _ = RustHost.ChatLogSetQuery("TAVERN", 0x07FFu, includeArea: true, speaker: "", caseSensitive: true, isRegex: false, filterMode: true, contextLines: 0, allSessions: false, out err);
            _ = RustHost.ChatLogRunSearchStep();
            RustHost.ChatLogViewMeta(out rc, out mc, out _, out _, out _);
            check.Expect(mc == 0, $"case-sensitive query misses uppercase (matches={mc})");

            // Regex match.
            _ = RustHost.ChatLogSetQuery("Secret|Goblin", 0x07FFu, includeArea: true, speaker: "", caseSensitive: false, isRegex: true, filterMode: true, contextLines: 0, allSessions: false, out err);
            _ = RustHost.ChatLogRunSearchStep();
            RustHost.ChatLogViewMeta(out rc, out mc, out _, out _, out _);
            check.Expect(err.Length == 0 && mc == 3, $"regex query matches 3 rows (matches={mc})");

            // Invalid regex error.
            _ = RustHost.ChatLogSetQuery("[unclosed", 0x07FFu, includeArea: true, speaker: "", caseSensitive: false, isRegex: true, filterMode: true, contextLines: 0, allSessions: false, out err);
            check.Expect(err.Length > 0, "invalid regex reports error message");

            // Channel mask + context ±1.
            _ = RustHost.ChatLogSetQuery("Secret", 0x07FFu, includeArea: true, speaker: "", caseSensitive: false, isRegex: false, filterMode: true, contextLines: 1, allSessions: false, out err);
            _ = RustHost.ChatLogRunSearchStep();
            RustHost.ChatLogViewMeta(out rc, out mc, out _, out _, out _);
            check.Expect(mc == 2 && rc >= 3, $"context ±1 includes surrounding rows (rows={rc}, matches={mc})");

            // Copy formatters + snippet export (portrait token stripped from copied text, [Area] skipped in legacy copy).
            string copyPlain = RustHost.ChatLogFormatCopy(0, rc > 0 ? rc - 1 : 0, legacyFmt: false);
            string copyLegacy = RustHost.ChatLogFormatCopy(0, rc > 0 ? rc - 1 : 0, legacyFmt: true);
            check.Expect(copyPlain.Length > 0 && !copyPlain.Contains("[@po_hu_f_01_t]", StringComparison.Ordinal), "plain FormatCopy strips portrait token");
            check.Expect(copyLegacy.Contains("[CHAT WINDOW TEXT]", StringComparison.Ordinal) && !copyLegacy.Contains("[Area]", StringComparison.Ordinal), "legacy FormatCopy emits NWN header and skips [Area]");

            string exported = RustHost.ChatLogExportSnippet(0, rc > 0 ? rc - 1 : 0, legacyFmt: false, t1);
            check.Expect(exported.Length > 0 && File.Exists(exported), $"ExportSnippet writes file ({exported})");

            // Cross-session search populates SearchHits badges.
            _ = RustHost.ChatLogSetQuery("tavern", 0x07FFu, includeArea: true, speaker: "", caseSensitive: false, isRegex: false, filterMode: true, contextLines: 0, allSessions: true, out err);
            bool searchBusy = true;
            for (int step = 0; step < 64 && searchBusy; step++)
            {
                _ = RustHost.ChatLogRunSearchStep();
                RustHost.ChatLogViewMeta(out _, out _, out _, out _, out searchBusy);
            }
            check.Expect(!searchBusy, "cross-session search drains to idle");
            List<ChatLogSessionEntry> searched = RustHost.ChatLogSessionsSnapshot();
            int sessionsWithHits = 0;
            foreach (ChatLogSessionEntry e in searched)
                if (e.SearchHits > 0) sessionsWithHits++;
            check.Expect(sessionsWithHits >= 2, $"cross-session search populates SearchHits badges on >=2 sessions ({sessionsWithHits})");

            // Verify file:// URI encoding for paths containing spaces.
            string spacePath = Path.Combine(tempDir, "Neverwinter Nights", "logs");
            string fileUri = ChatLogService.ToFileUri(spacePath);
            check.Expect(fileUri.StartsWith("file://", StringComparison.Ordinal) && fileUri.Contains("Neverwinter%20Nights", StringComparison.Ordinal),
                $"ToFileUri percent-encodes spaces ({fileUri})");

            // Verify FitFacePx sizing on high-res and compact viewports.
            LogBrowserWindow.FitFacePx(2544f, 1378f, 1f, out float fitBodyHi, out float fitSmallHi);
            check.Expect(fitBodyHi == 20f && fitSmallHi == 16f, $"FitFacePx(2544x1378, 1x) gives 20/16 ({fitBodyHi}/{fitSmallHi})");
            LogBrowserWindow.FitFacePx(800f, 600f, 1f, out float fitBodyLo, out float fitSmallLo);
            check.Expect(fitBodyLo <= fitBodyHi && fitSmallLo <= fitSmallHi && fitBodyLo >= TextRig.MinFontPx,
                $"FitFacePx(800x600, 1x) stays bounded ({fitBodyLo}/{fitSmallLo})");

            // Re-open full unfiltered view with a highlighted search match so Emit exercises all dynamic draw paths.
            _ = RustHost.ChatLogSetQuery("Secret", 0x07FFu, includeArea: true, speaker: "", caseSensitive: false, isRegex: false, filterMode: true, contextLines: 2, allSessions: true, out _);
            searchBusy = true;
            for (int step = 0; step < 64 && searchBusy; step++)
            {
                _ = RustHost.ChatLogRunSearchStep();
                RustHost.ChatLogViewMeta(out _, out _, out _, out _, out searchBusy);
            }
            searched = RustHost.ChatLogSessionsSnapshot();

            TestWindow(check, searched);
            TestCustomFolder(check, tempDir, cfg);
        }
        finally
        {
            RustHost.ChatLogResetForTest();
            try { Directory.Delete(tempDir, recursive: true); } catch { }
        }
        log.Info(check.Ok ? "ChatLogService.SelfCheck: passed" : "ChatLogService.SelfCheck: FAILED");
    }

    /// <summary>The player's own logs folder through the bridge: its state, the folder in use, and the copy.</summary>
    private static void TestCustomFolder(Checker check, string tempDir, in RustChatLogConfig cfg)
    {
        check.Expect(RustHost.ChatLogCustomDirState() == ChatLogDirState.Unset && RustHost.ChatLogCurrentLogsDir() == tempDir,
            "with no folder of their own the game's logs folder is in use");
        check.Expect(!RustHost.ChatLogCopyExisting(out RustChatLogCopyResult none) && none.Copied == 0, "nothing is copied without a folder");

        RustHost.ChatLogConfigure(tempDir, "NWN Logs", cfg);
        check.Expect(RustHost.ChatLogCustomDirState() == ChatLogDirState.NotAbsolute && RustHost.ChatLogCurrentLogsDir() == tempDir,
            "a path that is not absolute is refused and the game's folder stays in use");

        string own = Path.Combine(tempDir, "Moje Łogi");
        RustHost.ChatLogConfigure(tempDir, "\"" + own + "\"", cfg);
        check.Expect(RustHost.ChatLogCustomDirState() == ChatLogDirState.Ready && RustHost.ChatLogCurrentLogsDir() == own,
            "a quoted absolute path with a non-ASCII name is made and used");
        bool ran = RustHost.ChatLogCopyExisting(out RustChatLogCopyResult first);
        bool again = RustHost.ChatLogCopyExisting(out RustChatLogCopyResult second);
        int copied = Directory.GetFiles(own, "*.txt", SearchOption.AllDirectories).Length;
        check.Expect(ran && first.Copied == 4 && first.Failed == 0 && copied == 4, $"both sessions are copied in both formats ({first.Copied}, on disk {copied})");
        check.Expect(again && second.Copied == 0 && second.AlreadyThere == 4, $"a second copy adds nothing ({second.Copied}, {second.AlreadyThere})");
        _ = RustHost.ChatLogScanSessions();
        check.Expect(RustHost.ChatLogSessionsSnapshot().Count == 3, "the browser lists the copied sessions from the new folder");

        check.Expect(ChatLogService.DirLine(ChatLogDirState.Ready, announce: false) == null
            && ChatLogService.DirLine(ChatLogDirState.Unavailable, announce: false) != null
            && ChatLogService.CopyLine(true, new RustChatLogCopyResult { Copied = 3, Failed = 1 }).Contains("1 could not be copied", StringComparison.Ordinal),
            "a login speaks up only about a folder that fails, and a copy reports its failures");
    }

    private static void TestWindow(Checker check, List<ChatLogSessionEntry> sessions)
    {
        var atlas = new GlyphAtlas { LineHeight = 20f, Ascent = 15f };
        for (int c = 32; c < 127; c++) atlas.SetTestGlyph((char)c, 9f);
        atlas.SetTestGlyph(0x25BE, 10f);
        atlas.SetTestGlyph(0x25CF, 10f);
        atlas.SetTestGlyph(0x2500, 9f);
        atlas.SetTestGlyph(0x00B7, 5f);
        atlas.SetTestGlyph(0x00B1, 9f);
        atlas.SetTestGlyph(0x00D7, 9f);

        var win = new LogBrowserWindow();
        win.OpenAt(1280f, 720f, 1f, 0.96f, atlas, atlas, savedX: null, savedY: null, savedW: null, savedH: null, bodyPx: 20f);
        win.SetSessions(sessions);
        win.SyncViewMeta();
        check.Expect(win.Open && win.Contains(win.X + 20f, win.Y + 20f), "LogBrowserWindow opens centered and hit-tests inside");

        // Ctrl+F focuses search input.
        _ = win.KeyDown('f', SdlKeymod.LCtrl);
        check.Expect(win.WantsKeyboard && win.TextEditing, "Ctrl+F focuses search input");

        // Escape blurs search first, second Escape closes window.
        bool keptOpen = win.KeyDown(27u, 0);
        check.Expect(keptOpen && win.Open && !win.WantsKeyboard, "first Esc blurs focused search input");
        bool afterClose = win.KeyDown(27u, 0);
        check.Expect(!afterClose && !win.Open, "second Esc closes LogBrowserWindow");

        // Re-open and verify Shift+Click range selection on message rows.
        win.OpenAt(1280f, 720f, 1f, 0.96f, atlas, atlas, savedX: 100f, savedY: 60f, savedW: 1040f, savedH: 620f, bodyPx: 20f);
        win.SetSessions(sessions);
        win.SyncViewMeta();
        float msgX = win.X + 340f;
        float msgY = win.Y + 150f;
        if (win.RowCount >= 3)
        {
            _ = win.MouseDown(msgX, msgY, button: 1, sdlMods: 0, clicks: 1);
            int firstSel = win.SelectionStart;
            _ = win.MouseDown(msgX, msgY + 56f, button: 1, sdlMods: SdlKeymod.Shift, clicks: 1);
            check.Expect(win.SelectionStart == firstSel && win.SelectionCount >= 2, $"Shift+Click selects range (count={win.SelectionCount})");
        }

        // Every Emit call must rebuild chrome/rows (no early-out that skips native Skin frames), wrap long RP text,
        // emit portrait draw requests, and allocate 0 bytes.
        var batch = new VertexBatch(atlas.SolidU, atlas.SolidV);
        var skin = new ThemedSkin();
        Skin? s = skin.Begin(null);
        bool firstEmitted = win.Emit(batch, s, anim: false);
        s?.Flush();
        check.Expect(firstEmitted && batch.VertexCount > 0, "first Emit populates VertexBatch");
        check.Expect(win.MsgScroll.ContentH > win.RowCount * 28f, $"word wrapping expands long RP row height (contentH={win.MsgScroll.ContentH}, rows={win.RowCount})");
        bool sawPortrait = false;
        foreach (LogBrowserWindow.PortraitDraw pd in win.Portraits)
            if (pd.Resref == "po_hu_f_01_t") sawPortrait = true;
        check.Expect(sawPortrait, "Emit publishes PortraitDraw for row with portrait resref");

        // Mouse wheel must always be consumed inside window bounds (even when content does not overflow or is clamped).
        check.Expect(win.MouseWheel(win.X + 40f, win.Y + 40f, +1), "wheel up inside window is consumed");
        check.Expect(win.MouseWheel(win.X + 40f, win.Y + 40f, -1), "wheel down inside window is consumed");
        check.Expect(!win.MouseWheel(win.X - 50f, win.Y - 50f, -1), "wheel outside window passes through");

        // Hovering a header button sets tooltip state.
        _ = win.MouseMove(win.X + win.W - 80f, win.Y + 20f);
        check.Expect(win.Tip.Hovering && win.Tip.Text.Length > 0, $"hovering header button populates tooltip ('{win.Tip.Text}')");
        _ = win.MouseMove(win.X + 20f, win.Y + 20f);
        win.Tip.Cut();

        // Speakers dropdown pick must retain selected speaker (not revert to "All speakers").
        _ = win.SearchInput.Insert("Secret");
        win.SetSpeakers(new List<string> { "Bram", "Lyra" });
        float spkBtnX = win.X + win.W - 60f;
        float spkBtnY = win.Y + 100f;
        win.Drop.OpenAt(new[] { "All speakers", "Bram", "Lyra" }, 0, "speaker", spkBtnX - 100f, spkBtnY - 24f, spkBtnY, 160f, 28f, win.Y + win.H);
        _ = win.MouseDown(spkBtnX - 50f, spkBtnY + 42f, button: 1, sdlMods: 0, clicks: 1); // row 1 = "Bram"
        _ = RustHost.ChatLogRunSearchStep();
        win.SyncViewMeta();
        check.Expect(!win.Drop.Open && win.MatchCount == 1, $"speaker dropdown pick filters to Bram (matches={win.MatchCount})");

        // Restore full search view for 0-alloc steady-state Emit check.
        win.Drop.OpenAt(new[] { "All speakers", "Bram", "Lyra" }, 1, "speaker", spkBtnX - 100f, spkBtnY - 24f, spkBtnY, 160f, 28f, win.Y + win.H);
        _ = win.MouseDown(spkBtnX - 50f, spkBtnY + 14f, button: 1, sdlMods: 0, clicks: 1); // row 0 = "All speakers"
        _ = RustHost.ChatLogRunSearchStep();
        win.SyncViewMeta();
        check.Expect(win.MatchCount == 2, $"picking All speakers restores both matches (matches={win.MatchCount})");
        _ = win.Emit(batch, s, anim: false);

        bool allEmitted = true;
        bool allNonEmpty = true;
        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 64; i++)
        {
            bool emitted = win.Emit(batch, s, anim: false);
            if (!emitted) allEmitted = false;
            if (batch.VertexCount <= 0) allNonEmpty = false;
        }
        long alloc = before.Delta();
        check.Expect(allEmitted && allNonEmpty, "every steady-state Emit rebuilds non-empty frame (no skin flicker)");
        check.Expect(alloc == 0, $"steady-state Emit allocates 0 bytes (got {alloc})");
    }
}
