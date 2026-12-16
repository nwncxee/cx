using System;
using System.Text;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Why one record upload sent the whole table instead of the slots that moved. The reason a frame
/// crossed is the one number that separates a real table-wide edge from a ceiling that is simply too low.</summary>
internal enum RecordWhole : byte
{
    /// <summary>Nothing claimed this upload: it sends the moved slots.</summary>
    None,
    /// <summary>The first upload onto a device, whose table holds nothing yet.</summary>
    First,
    /// <summary>The GPU table was reallocated, so every slot in it is fresh memory.</summary>
    Grew,
    /// <summary>The ownership high-water mark moved, which reallocates the table.</summary>
    Owners,
    /// <summary>The world scene died: an area transition unstamped every record.</summary>
    AreaEdge,
    /// <summary>Cached texture handles were forgotten, which every record holding one outlives.</summary>
    Handles,
    /// <summary>The render device went, and with it everything the table described.</summary>
    Device,
    /// <summary>A debug dial changed what a record means.</summary>
    Knob,
    /// <summary>More slots moved in one frame than the hand-over list seats.</summary>
    Handover,
    /// <summary>More slots moved in one frame than the mark list seats.</summary>
    Marks,
}

/// <summary>The record upload's own books: per reason, how many uploads went whole, and what the delta path
/// cost on the frames that stayed on it.</summary>
internal sealed class RecordUploadState
{
    /// <summary>The reason the pending upload is whole -- the FIRST claim since the last upload.</summary>
    public RecordWhole Why = RecordWhole.First;
    public readonly long[] Wholes = new long[RecordUploads.WhyCount];
    public long WholeBytes, Deltas, DeltaRuns, DeltaBytes, Marks;
    /// <summary>Slots marked since the last upload -- the span the hand-over list's own overflow test covers.</summary>
    public int Pending;
    /// <summary>The most slots one upload's worth of staging marked, uncapped: the figure the seats are set from.</summary>
    public int MarksMax;
}

/// <summary>The record table's upload tally, read off the period line. A whole upload is the table's whole
/// capacity in bytes; a delta sends the merged runs of the slots that moved.</summary>
internal static class RecordUploads
{
    /// <summary>One slot per <see cref="RecordWhole"/> member, which the members run up to contiguously.</summary>
    internal const int WhyCount = (int)RecordWhole.Marks + 1;

    private static RecordUploadState _recUp = new();

    /// <summary>Claim the pending upload for <paramref name="why"/>; the first claim holds, so an edge that
    /// also floods the mark lists is not reported as their overflow. Racy by design: workers mark in parallel
    /// and the loser of a tie is the same frame's other reason.</summary>
    internal static void Claim(RecordWhole why)
    {
        _recUp.Why = (RecordWhole)RustHost.P19BatchesRecordUploadClaim((byte)_recUp.Why, (byte)why);
    }

    /// <summary>The slots one staging marked, counted whether or not the pending upload has already gone whole:
    /// what a crowded frame really moves is the figure the seats are set from.</summary>
    internal static void NoteMarks(int n)
        => _recUp.Pending = RustHost.P19BatchesRecordUploadNoteMarks(_recUp.Pending, n);

    private static RustRecordUploadTracker PackTracker(RecordUploadState s) => new()
    {
        Whole0 = s.Wholes[0], Whole1 = s.Wholes[1], Whole2 = s.Wholes[2], Whole3 = s.Wholes[3], Whole4 = s.Wholes[4],
        Whole5 = s.Wholes[5], Whole6 = s.Wholes[6], Whole7 = s.Wholes[7], Whole8 = s.Wholes[8], Whole9 = s.Wholes[9],
        WholeBytes = s.WholeBytes,
        Deltas = s.Deltas,
        DeltaRuns = s.DeltaRuns,
        DeltaBytes = s.DeltaBytes,
        Marks = s.Marks,
        Pending = s.Pending,
        MarksMax = s.MarksMax,
        Why = (byte)s.Why,
    };

    private static void UnpackTracker(in RustRecordUploadTracker t, RecordUploadState s)
    {
        s.Wholes[0] = t.Whole0; s.Wholes[1] = t.Whole1; s.Wholes[2] = t.Whole2; s.Wholes[3] = t.Whole3; s.Wholes[4] = t.Whole4;
        s.Wholes[5] = t.Whole5; s.Wholes[6] = t.Whole6; s.Wholes[7] = t.Whole7; s.Wholes[8] = t.Whole8; s.Wholes[9] = t.Whole9;
        s.WholeBytes = t.WholeBytes;
        s.Deltas = t.Deltas;
        s.DeltaRuns = t.DeltaRuns;
        s.DeltaBytes = t.DeltaBytes;
        s.Marks = t.Marks;
        s.Pending = t.Pending;
        s.MarksMax = t.MarksMax;
        s.Why = (RecordWhole)t.Why;
    }

    /// <summary>This upload sent the whole table, <paramref name="bytes"/> of records and handles.</summary>
    internal static void NoteWhole(long bytes)
    {
        RecordUploadState s = _recUp;
        RustRecordUploadTracker t = PackTracker(s);
        RustHost.P19BatchesRecordUploadNoteWhole(ref t, bytes);
        UnpackTracker(in t, s);
    }

    /// <summary>This upload sent <paramref name="runs"/> merged runs, <paramref name="bytes"/> in all.</summary>
    internal static void NoteDelta(int runs, long bytes)
    {
        RecordUploadState s = _recUp;
        RustRecordUploadTracker t = PackTracker(s);
        RustHost.P19BatchesRecordUploadNoteDelta(ref t, runs, bytes);
        UnpackTracker(in t, s);
    }

    internal static void ResetPeriod()
    {
        RecordUploadState s = _recUp;
        RustRecordUploadTracker t = PackTracker(s);
        RustHost.P19BatchesRecordUploadResetPeriod(ref t);
        UnpackTracker(in t, s);
    }

    /// <summary>The period's record traffic: the whole uploads by reason with their bytes, then what the delta
    /// path moved on the frames that stayed on it, and the worst frame's marks against the hand-over seats.</summary>
    internal static string Stats(long frames, int seats)
    {
        RecordUploadState s = _recUp;
        long whole = 0;
        for (int w = 0; w < WhyCount; w++) whole += s.Wholes[w];
        var sb = new StringBuilder($"record table {whole} whole upload(s) ({s.WholeBytes / 1048576.0:F0} MiB");
        for (int w = 1; w < WhyCount; w++)
            if (s.Wholes[w] > 0) sb.Append($", {(RecordWhole)w} {s.Wholes[w]}");
        float f = Math.Max(frames, 1);
        return sb.Append($") + {s.Deltas} delta(s) ({s.DeltaBytes / 1048576.0:F1} MiB, {s.DeltaRuns / f:F0} runs/frame), "
                       + $"{s.Marks / f:F0} slots/frame marked, worst frame {s.MarksMax} of {seats} hand-over seats").ToString();
    }

    /// <summary>The tally against a hand-made sequence: two claimed whole uploads, one unclaimed (which reads as
    /// the reallocation it can only be), and one delta. Oracle: the counts and byte totals as literals.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        RecordUploadState was = _recUp;
        _recUp = new RecordUploadState { Why = RecordWhole.None };
        try
        {
            const int sevenRuns = 7, fourSlots = 4, nineSlots = 9;
            const long oneMiB = 1048576, halfMiB = 524288;
            check.Expect(_recUp.Wholes.Length == Enum.GetValues<RecordWhole>().Length,
                         $"every reason has a tally slot ({_recUp.Wholes.Length} for the enum's {Enum.GetValues<RecordWhole>().Length})");
            Claim(RecordWhole.Owners);
            Claim(RecordWhole.Handover);
            NoteWhole(oneMiB);
            check.Expect(_recUp.Wholes[(int)RecordWhole.Owners] == 1 && _recUp.Wholes[(int)RecordWhole.Handover] == 0,
                         "the first claim holds and the second is not counted");
            NoteMarks(fourSlots);
            NoteDelta(sevenRuns, halfMiB);
            check.Expect(_recUp.Deltas == 1 && _recUp.DeltaRuns == sevenRuns && _recUp.MarksMax == fourSlots,
                         "a delta counts its runs and the slots the staging marked");
            NoteWhole(oneMiB);
            check.Expect(_recUp.Wholes[(int)RecordWhole.Grew] == 1,
                         "an upload no edge claimed is the reallocation that needs no claim");
            Claim(RecordWhole.AreaEdge);
            NoteWhole(halfMiB);
            check.Expect(_recUp.WholeBytes == oneMiB + oneMiB + halfMiB && _recUp.Wholes[(int)RecordWhole.AreaEdge] == 1,
                         $"three whole uploads carry 2.5 MiB between them (got {_recUp.WholeBytes} bytes)");
            NoteMarks(fourSlots);
            NoteMarks(nineSlots);
            NoteWhole(halfMiB);
            check.Expect(_recUp.MarksMax == fourSlots + nineSlots && _recUp.Marks == fourSlots + fourSlots + nineSlots,
                         $"one frame's marks accumulate and are reported uncapped (worst {_recUp.MarksMax})");
            ResetPeriod();
            check.Expect(_recUp.Wholes[(int)RecordWhole.AreaEdge] == 0 && _recUp.Deltas == 0 && _recUp.MarksMax == 0,
                         "the next period starts from zero");
        }
        finally
        {
            _recUp = was;
        }
        log.Info(check.Ok ? "RecordUploads.SelfCheck: passed" : "RecordUploads.SelfCheck: FAILED -- see above");
    }
}
