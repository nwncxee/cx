using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Dialog;

public sealed unsafe partial class DialogService
{
    /// <summary>Off-device concurrency proof: races alternating 8-reply and 1-reply pages against concurrent
    /// <see cref="Relayout"/> calls and lock-free <see cref="_frame"/> reads, and checks <see cref="NeedsFrameRebuild"/>
    /// on atlas-epoch advances, incremental sheet patches, and scaled-face appends.</summary>
    private static void RebuildConcurrencySelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DialogService.RebuildConcurrencySelfCheck");
        var ta = new GlyphAtlas { LineHeight = 20f, Ascent = 15f, SolidU = 0.5f, SolidV = 0.5f };
        ta.SetTestGlyph(' ', 4f, 0, 0);
        for (char ch = '!'; ch <= '~'; ch++) ta.SetTestGlyph(ch, 7f, 6, 12);

        string[] longTexts =
        {
            "<cAAA>First</c> reply option", "Second reply option", "Third reply option", "Fourth reply option",
            "Fifth reply option", "Sixth reply option", "Seventh reply option", "Eighth reply option",
        };
        string[] shortTexts = { "Farewell." };

        var longRecs = new ExoStringRec[longTexts.Length];
        var longIdx = new uint[longTexts.Length];
        var shortRecs = new ExoStringRec[shortTexts.Length];
        var shortIdx = new uint[shortTexts.Length];
        var pins = new GCHandle[longTexts.Length + shortTexts.Length];

        GlyphAtlas? prevFace = _built.TestFace;
        ExtenderLog? prevLog = _log;
        bool prevOwns = _engineOwns;

        using var start = new ManualResetEventSlim(false);
        int ready = 0, faultLogs = 0;
        bool done = false;
        Exception? fault = null;
        Thread? t1 = null, t2 = null;
        bool t1Started = false, t2Started = false;

        try
        {
            int pi = 0;
            for (int i = 0; i < longTexts.Length; i++)
            {
                byte[] utf8 = Encoding.UTF8.GetBytes(longTexts[i]);
                pins[pi] = GCHandle.Alloc(utf8, GCHandleType.Pinned);
                longRecs[i].Buf = (byte*)pins[pi++].AddrOfPinnedObject();
                longRecs[i].Len = (uint)utf8.Length;
                longIdx[i] = (uint)(i + 1);
            }
            for (int i = 0; i < shortTexts.Length; i++)
            {
                byte[] utf8 = Encoding.UTF8.GetBytes(shortTexts[i]);
                pins[pi] = GCHandle.Alloc(utf8, GCHandleType.Pinned);
                shortRecs[i].Buf = (byte*)pins[pi++].AddrOfPinnedObject();
                shortRecs[i].Len = (uint)utf8.Length;
                shortIdx[i] = 100u;
            }

            Close();
            _engineOwns = false;
            _dialogId = 42;
            _visible = true;
            _npcText = "Greetings, adventurer.";
            _speakerName = "Guard";
            _built.TestFace = ta;
            _log = new ExtenderLog { Tap = line => { if (line.Contains("fault")) Interlocked.Increment(ref faultLogs); } };

            t1 = new Thread(() =>
            {
                try
                {
                    Interlocked.Increment(ref ready);
                    start.Wait();
                    fixed (ExoStringRec* lrp = longRecs, srp = shortRecs)
                    fixed (uint* lip = longIdx, sip = shortIdx)
                    {
                        ShowDialogRepliesFn show = &OnShowReplies;
                        for (int iter = 0; iter < 200; iter++)
                        {
                            if ((iter & 1) == 0) show(IntPtr.Zero, longRecs.Length, (IntPtr)lrp, (IntPtr)lip, 0, (uint)iter, 0);
                            else show(IntPtr.Zero, shortRecs.Length, (IntPtr)srp, (IntPtr)sip, 0, (uint)iter, 0);
                        }
                    }
                }
                catch (Exception e) { Interlocked.CompareExchange(ref fault, e, null); }
                finally { Volatile.Write(ref done, true); }
            }) { IsBackground = true };

            t2 = new Thread(() =>
            {
                try
                {
                    Interlocked.Increment(ref ready);
                    start.Wait();
                    int n = 0;
                    while (!Volatile.Read(ref done) || n < 10)
                    {
                        Relayout();
                        n++;
                    }
                }
                catch (Exception e) { Interlocked.CompareExchange(ref fault, e, null); }
            }) { IsBackground = true };

            t1.Start();
            t1Started = true;
            t2.Start();
            t2Started = true;
            while (Volatile.Read(ref ready) < 2) Thread.Yield();
            start.Set();

            int observed = 0, invalid = 0;
            while (!Volatile.Read(ref done))
            {
                DialogFrame? snap = _frame;
                if (snap != null)
                {
                    observed++;
                    if ((snap.Hits.Length != 8 && snap.Hits.Length != 1) || snap.ContentCount <= 0) invalid++;
                }
                Thread.Yield();
            }
            t1.Join();
            t2.Join();

            DialogFrame? finalFrame = _frame;
            if (finalFrame != null)
            {
                observed++;
                if ((finalFrame.Hits.Length != 8 && finalFrame.Hits.Length != 1) || finalFrame.ContentCount <= 0) invalid++;
            }

            check.Expect(fault == null && faultLogs == 0,
                $"concurrent page swaps + Relayout throw no exceptions (fault={fault?.GetType().Name}, faultLogs={faultLogs})");
            check.Expect(observed > 0 && invalid == 0 && finalFrame != null && finalFrame.Hits.Length == 1,
                $"every published DialogFrame is consistent (observed={observed}, invalid={invalid}, finalHits={finalFrame?.Hits.Length})");

            if (finalFrame != null)
            {
                check.Expect(!NeedsFrameRebuild(finalFrame, finalFrame.Scale, finalFrame.Vw, finalFrame.Vh, finalFrame.ThemeEpoch, finalFrame.AtlasEpoch, finalFrame.SheetPatchSeq, dirty: false),
                    "matching scale/viewport/theme/atlas/patch epochs do not trigger a rebuild");
                check.Expect(NeedsFrameRebuild(finalFrame, finalFrame.Scale, finalFrame.Vw, finalFrame.Vh, finalFrame.ThemeEpoch, finalFrame.AtlasEpoch + 1, finalFrame.SheetPatchSeq, dirty: false),
                    "advancing TextRig.AtlasEpoch triggers a rebuild on Draw");
                check.Expect(NeedsFrameRebuild(finalFrame, finalFrame.Scale, finalFrame.Vw, finalFrame.Vh, finalFrame.ThemeEpoch, finalFrame.AtlasEpoch, finalFrame.SheetPatchSeq + 1, dirty: false),
                    "advancing TextRig.SheetPatchSeq (incremental face append) triggers a rebuild on Draw");
                check.Expect(NeedsFrameRebuild(finalFrame, finalFrame.Scale, finalFrame.Vw, finalFrame.Vh, finalFrame.ThemeEpoch, finalFrame.AtlasEpoch, finalFrame.SheetPatchSeq, dirty: true),
                    "NeedsRebuild flag (scaled face append) triggers a rebuild on Draw");
                _built.NeedsRebuild = true;
                Rebuild();
                DialogFrame? rebuilt = _frame;
                check.Expect(!_built.NeedsRebuild && rebuilt != null && rebuilt.AtlasEpoch == TextRig.AtlasEpoch && rebuilt.SheetPatchSeq == TextRig.SheetPatchSeq,
                    "Rebuild clears NeedsRebuild and stamps current AtlasEpoch and SheetPatchSeq onto the frame");
            }
        }
        finally
        {
            Volatile.Write(ref done, true);
            start.Set();
            if (t1Started) t1!.Join();
            if (t2Started) t2!.Join();
            foreach (GCHandle pin in pins) if (pin.IsAllocated) pin.Free();
            _built.TestFace = prevFace;
            _log = prevLog;
            _engineOwns = prevOwns;
            Close();
        }

        if (check.Ok) log.Info("DialogService.RebuildConcurrencySelfCheck: passed");
    }
}
