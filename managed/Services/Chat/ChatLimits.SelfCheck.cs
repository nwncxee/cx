using System;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;

namespace CX.Services.Chat;

/// <summary>The chat's limits at their edges: the store's ring, the caret's selection and the counter's cap.</summary>
internal static class ChatLimitsSelfCheck
{
    /// <summary>Oracle: the store's 2,048 lines, the 4,000-character cap at 90% (3,600) and the caret positions,
    /// written by hand.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "ChatLimits.SelfCheck");
        var store = new ChatStore();
        for (int i = 0; i <= 2048; i++)
            store.Append(new ChatLine(1u, "", 0, "", [new ColorRun("x", 1, 1, 1)], DateTime.UtcNow, i.ToString()));
        var dest = new ChatLine[2100];
        int n = 0;
        bool wrapped = true;
        try { n = store.View(uint.MaxValue, null, dest); }
        catch (IndexOutOfRangeException) { wrapped = false; }
        check.Expect(!wrapped || n == 2048, $"Capacity: 2,049 lines leave 2,048 in view, not {n}");
        check.Expect(wrapped && n > 0 && dest[0].RawText == "2048" && dest[n - 1].RawText == "1",
            "the ring wraps to the oldest line kept, the second one written");

        var edit = new EditBuffer();
        edit.Insert("abc");
        edit.SetCaret(3, true);
        check.Expect(!edit.HasSelection, "a selection collapsed to its caret is no selection");

        check.Expect(InputStripLayout.ShowsCap(3600) && !InputStripLayout.ShowsCap(3599), "CounterWarn: the cap shows from 3,600 characters on");

        // Ingest clip: oracle is MaxIngestChars (8,192) and the token widths (open 6, close 4), by hand.
        check.Expect(ReferenceEquals(ChatService.ClipIngested("hi"), "hi"), "a short line is kept as it is");
        string atCap = new string('a', ChatService.MaxIngestChars);
        check.Expect(ChatService.ClipIngested(atCap).Length == ChatService.MaxIngestChars, "a line exactly at the cap is not clipped");
        string over = ChatService.ClipIngested(new string('a', ChatService.MaxIngestChars * 4));
        check.Expect(over.Length == ChatService.MaxIngestChars + ChatService.ClipMarker.Length && over.EndsWith(ChatService.ClipMarker, StringComparison.Ordinal),
            $"a 32,768-char line keeps 8,192 chars and the marker, got {over.Length}");
        string halfOpen = new string('a', ChatService.MaxIngestChars - 3) + "<c" + (char)0x10 + (char)0x20 + (char)0x30 + ">tail";
        string clippedOpen = ChatService.ClipIngested(halfOpen);
        check.Expect(clippedOpen == new string('a', ChatService.MaxIngestChars - 3) + ChatService.ClipMarker,
            "a colour open the cut would halve is dropped whole");
        string halfClose = new string('a', ChatService.MaxIngestChars - 2) + "</c>tail";
        check.Expect(ChatService.ClipIngested(halfClose) == new string('a', ChatService.MaxIngestChars - 2) + ChatService.ClipMarker,
            "a colour close the cut would halve is dropped whole");
        string wholeOpen = new string('a', ChatService.MaxIngestChars - 6) + "<c" + (char)0x10 + (char)0x20 + (char)0x30 + ">tail";
        check.Expect(ChatService.ClipIngested(wholeOpen).Length == ChatService.MaxIngestChars + ChatService.ClipMarker.Length,
            "a colour open that ends at the cut is kept");

        // Tell log burst: 3 per 1,000 ms window, by hand.
        var burst = new LogBurst(3, 1000);
        int passed = 0;
        for (int i = 0; i < 10; i++) if (burst.Allow(0, null)) passed++;
        check.Expect(passed == 3 && burst.Held == 7, $"a burst of 10 lets 3 through and holds 7, got {passed}/{burst.Held}");
        check.Expect(burst.Allow(1000, null) && burst.Held == 0, "the next window lets a line through and resets the held count");
        log.Info(check.Ok ? "ChatLimits.SelfCheck: passed" : "ChatLimits.SelfCheck: FAILED");
    }
}
