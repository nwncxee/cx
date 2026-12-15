using System;
using System.IO;
using System.IO.Compression;
using System.Text;

namespace CX.Framework;

/// <summary>General » About's <c>Save my log for a bug report</c> and <c>Save bug report (.zip)</c>:
/// <c>cx-report.log</c> is a still copy of <c>cx.log</c> beside it, and <c>cx-bugreport.zip</c> bundles that log
/// snapshot together with <c>/knobs</c> (including GPU/driver info) and any recent <c>cx_frame_dump/frame.txt</c>.</summary>
internal static class LogReport
{
    internal const string FileName = LogParts.ReportName;
    internal const string BundleName = "cx-bugreport.zip";

    /// <summary>What a press saves from, copies with and reports to; a self-check swaps in its own for the press.</summary>
    internal sealed class LogReportState
    {
        public Func<LogParts.Saved> Save = ExtenderLog.SaveReport;
        public Func<string, bool> Copy = CX.Ui.SelectableText.Copy;
        public ExtenderLog? Log;
    }

    internal static LogReportState State = new();

    /// <summary>The press: save the copy, put its path on the clipboard, and say in cx.log where it is.</summary>
    internal static void Press()
    {
        LogReportState s = State;
        ExtenderLog? log = s.Log ?? KnobGroup.Log;
        LogParts.Saved saved = s.Save();
        if (saved.Path == null) { log?.Info($"About: {FileName} was not saved: {saved.Why}"); return; }
        log?.Info(s.Copy(saved.Path) ? $"About: saved {saved.Path}, and its path is on the clipboard"
                                     : $"About: saved {saved.Path}, but the clipboard refused its path");
    }

    /// <summary>Save a single uploadable <c>cx-bugreport.zip</c> beside <c>cx.log</c> containing the frozen log,
    /// <c>/knobs</c> + GPU/driver summary, and the latest framedump if present, then copy its path.</summary>
    internal static void PressBundle()
    {
        LogReportState s = State;
        ExtenderLog? log = s.Log ?? KnobGroup.Log;
        LogParts.Saved saved = s.Save();
        if (saved.Path == null) { log?.Info($"About: {BundleName} was not saved: {saved.Why}"); return; }
        string dir = Path.GetDirectoryName(saved.Path) ?? UserFolders.Logs;
        string zipPath = Path.Combine(dir, BundleName);
        string tmpPath = zipPath + ".tmp";
        try
        {
            if (File.Exists(tmpPath)) File.Delete(tmpPath);
            using (var fs = new FileStream(tmpPath, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var zip = new ZipArchive(fs, ZipArchiveMode.Create))
            {
                zip.CreateEntryFromFile(saved.Path, FileName, CompressionLevel.Optimal);
                ZipArchiveEntry knobs = zip.CreateEntry("knobs.txt", CompressionLevel.Optimal);
                using (var sw = new StreamWriter(knobs.Open(), Encoding.UTF8))
                    sw.Write(KnobSurface.Report());
                string frameDump = Path.Combine(UserFolders.Logs, "cx_frame_dump", "frame.txt");
                if (File.Exists(frameDump))
                    zip.CreateEntryFromFile(frameDump, "frame.txt", CompressionLevel.Optimal);
            }
            File.Move(tmpPath, zipPath, overwrite: true);
            log?.Info(s.Copy(zipPath) ? $"About: saved {zipPath}, and its path is on the clipboard"
                                      : $"About: saved {zipPath}, but the clipboard refused its path");
        }
        catch (Exception ex)
        {
            try { if (File.Exists(tmpPath)) File.Delete(tmpPath); } catch { }
            log?.Info($"About: {BundleName} failed: {ex.Message}");
        }
    }
}
