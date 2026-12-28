using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Services.Chat.Core;
using CX.Ui;

namespace CX.Services.ChatLog;

/// <summary>
/// Always-on session chat log rotator and virtualized in-game log browser service.
/// Hooks the read-only chat ingest tap (independent of <c>chat.enabled</c>), drives dual-format Rust logging
/// on a background I/O thread, runs search/scan work on a background search thread, and hosts
/// <see cref="LogBrowserWindow"/> inside <see cref="UiHost"/>.
/// </summary>
public sealed unsafe class ChatLogService : IExtenderService
{
    private const string FaceOwner = "chatlog";
    private const int MaxIngestChars = 8192;
    private const uint ObjectInvalid = 0x7f000000u; // not-an-offset: NWN OBJECT_INVALID sentinel
    private const uint TellFlag = 0x002u; // not-an-offset: chat channel flag
    private const int FlushWakeThreshold = 32;

    private sealed class ServiceState
    {
        public ExtenderLog? Log;
        public readonly object UiGate = new();
        public readonly LogBrowserWindow Win = new();
        public Window? HostWin;
        public VertexBatch? Batch;
        public VertexBatch? OverlayBatch;
        public readonly List<LogBrowserWindow.PortraitDraw> DrawPortraitsBuf = new(32);
        public readonly ThemedSkin Skin = new();
        public GlyphAtlas? BodyFace, SmallFace;
        public float BodyPx, SmallPx;
        public float LastVpW, LastVpH, LastScale, LastOpacity, LastUiScale;
        public int Epoch = -1;

        public readonly AutoResetEvent IoWake = new(false);
        public readonly AutoResetEvent SearchWake = new(false);
        public Thread? IoThread;
        public Thread? SearchThread;
        public volatile bool Stop;
        public int PendingLines;
        public long Faults;

        public string LastLogsDir = "";
        public string LastCustomDir = "";
        /// <summary>Ask the search thread whether the player's own logs folder works; <see cref="AnnounceDir"/> also
        /// says so when it does.</summary>
        public volatile bool PendingDirCheck;
        public volatile bool AnnounceDir;
        public int Copying;
        /// <summary>A line for the player from a background thread, shown by the next frame in a module.</summary>
        public string? PlayerLine;
        public bool WasInModule;
        public string LastServer = "";
        public string LastChar = "";
        public long NextIdentityPollTick;
        public uint LastAreaId;
        public IntPtr LastAreaPtr;
        public IntPtr LastAreaNameBuf;
        public uint LastAreaNameLen;

        public int KeyCode;
        public int KeyMods;
        public float LastMouseX, LastMouseY;
        public volatile bool OpenWanted;

        public volatile bool PendingScan;
        public volatile bool PendingOpen;
        public long PendingOpenId;
        public volatile bool PendingSearchStep;
        public readonly object SnapGate = new();
        public List<ChatLogSessionEntry>? ReadySessions;
        public List<string>? ReadySpeakers;
    }

    private static readonly ServiceState _s = new();
    private static readonly IChordConsumer _chord = new ChatLogChord();

    private static bool Visible => GameGate.InGame || GameGate.AtMainMenu || GameGate.OptionsOpen;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _ = ChatLogKnobs.G;

        ChatLogKnobs.Callbacks.OnOpenRequested = RequestOpen;
        ChatLogKnobs.Callbacks.OnOpenFolderRequested = OpenLogsFolder;
        ChatLogKnobs.Callbacks.OnCopyRequested = CopyExistingLogs;
        ChatLogKnobs.Callbacks.OnConfigChanged = SyncConfig;
        ChatLogKnobs.Key.Changed = UpdateKeybind;

        SelfCheckGuard.Run("ChatLogService", log, () => ChatLogSelfCheck.Run(log));

        UpdateKeybind();
        WireWindow();
        _s.HostWin = NewHostWindow();
        UiHost.AddChordConsumer(_chord);
        KnobPanelService.SetOpenHooks(
            beforeOpen: static () =>
            {
                _s.OpenWanted = false;
                CloseBrowser();
            },
            afterOpen: null);

        CommandRegistry.Global.Register(
            "/logs",
            "Open the chat log browser (subcommands: open, close, folder, flush)",
            HandleLogsCommand,
            exempt: false);

        _s.LastCustomDir = ChatLogKnobs.Dir.V;
        SyncConfig();

        if (EngineLink.InClient())
        {
            _ = RustHost.ChatInitTap(hooks);
            RustHost.ChatSetLogIngestCb((nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, uint, uint, int, uint, int, byte*, nuint, void>)&OnRustLogIngest);
            StartThreads();
            FrameRegistry.Global.Register(FramePhase.Start, 10, OnFrame, "ChatLog.frame", log);
        }
    }

    /// <summary>Flush all pending chat log lines synchronously during client shutdown.</summary>
    public static void Quit()
    {
        _s.Stop = true;
        try { _s.IoWake.Set(); } catch { }
        try { _s.SearchWake.Set(); } catch { }
        try { _ = RustHost.ChatLogFlushTick(forceAll: true); } catch { }
    }

    internal static void SyncConfig()
    {
        string dir = UserFolders.Logs;
        _s.LastLogsDir = dir;
        byte layout = ChatLogKnobs.Layout.V switch
        {
            "server_char" => 1,
            "flat" => 2,
            _ => 0,
        };
        byte split = ChatLogKnobs.Split.V switch
        {
            "daily" => 1,
            "daily_all" => 2,
            _ => 0,
        };
        var cfg = new RustChatLogConfig
        {
            Enabled = ChatLogKnobs.Enabled.V ? (byte)1 : (byte)0,
            Layout = layout,
            Split = split,
            Combat = ChatLogKnobs.Combat.V ? (byte)1 : (byte)0,
            Areas = ChatLogKnobs.Areas.V ? (byte)1 : (byte)0,
            MaxMb = (uint)Math.Clamp(ChatLogKnobs.MaxMb.V, 0, 512),
            KeepDays = (uint)Math.Max(0, ChatLogKnobs.KeepDays.V),
            MaxTotalMb = (uint)Math.Max(0, ChatLogKnobs.MaxTotalMb.V),
        };
        string custom = ChatLogKnobs.Dir.V;
        RustHost.ChatLogConfigure(dir, custom, cfg);
        if (string.Equals(custom, _s.LastCustomDir, StringComparison.Ordinal)) return;
        _s.LastCustomDir = custom;
        _s.AnnounceDir = true;
        _s.PendingDirCheck = true;
        _s.PendingScan = true;
        _s.SearchWake.Set();
    }

    /// <summary>What the player reads about their own logs folder; null when there is nothing to say.</summary>
    internal static string? DirLine(ChatLogDirState state, bool announce) => state switch
    {
        ChatLogDirState.NotAbsolute => "Chat logs: the folder in \"Save logs to folder\" is not a full path on a drive of this computer. Logs go to the game's logs folder.",
        ChatLogDirState.Unavailable => "Chat logs: your logs folder cannot be written to right now. Logs go to the game's logs folder.",
        ChatLogDirState.Ready when announce => "Chat logs are now saved to your folder. \"Copy existing logs there\" brings the older ones over.",
        ChatLogDirState.Unset when announce => "Chat logs are now saved to the game's logs folder.",
        _ => null,
    };

    /// <summary>What the player reads once their logs are copied.</summary>
    internal static string CopyLine(bool ran, in RustChatLogCopyResult r)
    {
        if (!ran) return "Chat logs: set \"Save logs to folder\" to a folder that can be written to, then copy again.";
        string failed = r.Failed > 0 ? $", {r.Failed} could not be copied" : "";
        return $"Chat logs: {r.Copied} file(s) copied, {r.AlreadyThere} already there{failed}.";
    }

    private static void CopyExistingLogs()
    {
        if (Interlocked.Exchange(ref _s.Copying, 1) != 0) return;
        var t = new Thread(static () =>
        {
            try
            {
                bool ran = RustHost.ChatLogCopyExisting(out RustChatLogCopyResult r);
                Volatile.Write(ref _s.PlayerLine, CopyLine(ran, r));
                _s.PendingScan = true;
                _s.SearchWake.Set();
            }
            catch (Exception ex)
            {
                try { _s.Log?.Info($"ChatLogService: copy fault ({ex.GetType().Name})"); } catch { }
            }
            finally { Volatile.Write(ref _s.Copying, 0); }
        })
        {
            IsBackground = true,
            Name = "cx-chatlog-copy",
            Priority = ThreadPriority.BelowNormal,
        };
        t.Start();
    }

    private static void UpdateKeybind()
    {
        KeyNames.ParseChord(ChatLogKnobs.Key.V, out int code, out int mods);
        _s.KeyCode = code;
        _s.KeyMods = mods;
    }

    private static string? HandleLogsCommand(string args)
    {
        string a = args.Trim().ToLowerInvariant();
        switch (a)
        {
            case "":
                ToggleOpen();
                return null;
            case "open":
                RequestOpen();
                return null;
            case "close":
                CloseBrowser();
                return null;
            case "folder":
                OpenLogsFolder();
                return "Logs: opening chat logs folder";
            case "flush":
                uint n = RustHost.ChatLogFlushTick(forceAll: true);
                return $"Logs: flushed {n} line(s)";
            default:
                return "Usage: /logs [open|close|folder|flush]";
        }
    }

    internal static void ToggleOpen()
    {
        lock (_s.UiGate)
        {
            if (_s.Win.Open)
            {
                CloseLocked();
                return;
            }
        }
        RequestOpen();
    }

    internal static void RequestOpen() => _s.OpenWanted = true;

    internal static void CloseBrowser()
    {
        lock (_s.UiGate) CloseLocked();
    }

    private static void CloseLocked()
    {
        _s.Win.Close();
        if (_s.HostWin is { } hw)
        {
            hw.SuppressChords = false;
            if (hw.WantsKeyboard) UiHost.RequestKeyboard(hw, false);
        }
    }

    internal static string ToFileUri(string path) => new Uri(Path.GetFullPath(path)).AbsoluteUri;

    private static void ApplyCleanDesktopEnv(ProcessStartInfo psi)
    {
        psi.Environment.Remove("LD_PRELOAD");
        psi.Environment.Remove("CX_MANAGED");
        psi.Environment.Remove("LD_AUDIT");
        if (psi.Environment.TryGetValue("SYSTEM_LD_LIBRARY_PATH", out string? sysLd) && !string.IsNullOrEmpty(sysLd))
            psi.Environment["LD_LIBRARY_PATH"] = sysLd;
        else
            psi.Environment.Remove("LD_LIBRARY_PATH");
    }

    private static bool TryLaunchLinux(string tool, string[] args, out string diag)
    {
        try
        {
            var psi = new ProcessStartInfo { FileName = tool, UseShellExecute = false };
            for (int i = 0; i < args.Length; i++)
                psi.ArgumentList.Add(args[i]);
            ApplyCleanDesktopEnv(psi);
            using Process? p = Process.Start(psi);
            if (p == null)
            {
                diag = tool + " did not start";
                return false;
            }
            if (!p.WaitForExit(1500))
            {
                diag = "";
                return true;
            }
            if (p.ExitCode == 0)
            {
                diag = "";
                return true;
            }
            diag = $"{tool} exited {p.ExitCode}";
            return false;
        }
        catch (Exception ex)
        {
            diag = $"{tool} ({ex.GetType().Name})";
            return false;
        }
    }

    internal static void OpenLogsFolder()
    {
        string dir = Path.Combine(RustHost.ChatLogCurrentLogsDir(), "chat", "legacy");
        try { Directory.CreateDirectory(dir); } catch { }
        _ = SelectableText.Copy(dir);

        var t = new Thread(() =>
        {
            try
            {
                if (OperatingSystem.IsWindows())
                {
                    Process.Start(new ProcessStartInfo { FileName = dir, UseShellExecute = true });
                    return;
                }
                if (TryLaunchLinux("xdg-open", new[] { dir }, out string d1)) return;
                if (TryLaunchLinux("dbus-send", new[]
                {
                    "--session",
                    "--dest=org.freedesktop.FileManager1",
                    "--type=method_call",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowFolders",
                    "array:string:" + ToFileUri(dir),
                    "string:",
                }, out string d2)) return;
                if (TryLaunchLinux("gio", new[] { "open", dir }, out string d3)) return;
                try { _s.Log?.Info($"ChatLogService: failed to open logs folder ({d1}; {d2}; {d3}); path copied to clipboard"); } catch { }
            }
            catch (Exception ex)
            {
                try { _s.Log?.Info($"ChatLogService: failed to open folder ({ex.GetType().Name})"); } catch { }
            }
        })
        {
            IsBackground = true,
            Name = "cx-chatlog-open",
            Priority = ThreadPriority.BelowNormal,
        };
        t.Start();
    }

    private static void WireWindow()
    {
        _s.Win.OnRequestScan = static () =>
        {
            _s.PendingScan = true;
            _s.SearchWake.Set();
        };
        _s.Win.OnRequestOpenSession = static id =>
        {
            Interlocked.Exchange(ref _s.PendingOpenId, (long)id);
            _s.PendingOpen = true;
            _s.SearchWake.Set();
        };
        _s.Win.OnRequestQuery = static () =>
        {
            _s.PendingSearchStep = true;
            _s.SearchWake.Set();
        };
        _s.Win.OnOpenFolder = OpenLogsFolder;
        _s.Win.OnBoundsChanged = static (x, y, w, h) => ChatLogKnobs.Placement.SaveBounds(x, y, w, h, TextRig.ViewportW, TextRig.ViewportH);
        _s.Win.OnClosed = static () =>
        {
            if (_s.HostWin is { } hw)
            {
                hw.SuppressChords = false;
                if (hw.WantsKeyboard) UiHost.RequestKeyboard(hw, false);
            }
        };
    }

    private static void StartThreads()
    {
        _s.Stop = false;
        var io = new Thread(IoLoop)
        {
            IsBackground = true,
            Name = "cx-chatlog-io",
            Priority = ThreadPriority.BelowNormal,
        };
        var search = new Thread(SearchLoop)
        {
            IsBackground = true,
            Name = "cx-chatlog-search",
            Priority = ThreadPriority.BelowNormal,
        };
        _s.IoThread = io;
        _s.SearchThread = search;
        io.Start();
        search.Start();
    }

    private static void IoLoop()
    {
        while (!_s.Stop)
        {
            _ = _s.IoWake.WaitOne(250);
            if (_s.Stop) break;
            try
            {
                _ = RustHost.ChatLogFlushTick(forceAll: false);
            }
            catch (Exception ex)
            {
                if (_s.Faults++ == 0)
                    try { _s.Log?.Info($"ChatLogService: IO fault ({ex.GetType().Name})"); } catch { }
            }
        }
    }

    private static void SearchLoop()
    {
        while (!_s.Stop)
        {
            _ = _s.SearchWake.WaitOne(500);
            if (_s.Stop) break;
            try
            {
                if (_s.PendingDirCheck)
                {
                    _s.PendingDirCheck = false;
                    bool announce = _s.AnnounceDir;
                    _s.AnnounceDir = false;
                    if (DirLine(RustHost.ChatLogCustomDirState(), announce) is { } line)
                        Volatile.Write(ref _s.PlayerLine, line);
                }
                if (_s.PendingScan)
                {
                    _s.PendingScan = false;
                    _ = RustHost.ChatLogScanSessions();
                    List<ChatLogSessionEntry> list = RustHost.ChatLogSessionsSnapshot();
                    List<string> speakers = RustHost.ChatLogSpeakersSnapshot();
                    lock (_s.SnapGate)
                    {
                        _s.ReadySessions = list;
                        _s.ReadySpeakers = speakers;
                    }
                }
                if (_s.PendingOpen)
                {
                    _s.PendingOpen = false;
                    ulong id = (ulong)Interlocked.Read(ref _s.PendingOpenId);
                    _ = RustHost.ChatLogOpenSession(id);
                    List<string> speakers = RustHost.ChatLogSpeakersSnapshot();
                    lock (_s.SnapGate) _s.ReadySpeakers = speakers;
                    _s.PendingSearchStep = true;
                }
                if (_s.PendingSearchStep)
                {
                    int steps = 0;
                    bool busy = true;
                    while ((_s.PendingSearchStep || busy) && !_s.Stop && !_s.PendingScan && !_s.PendingOpen)
                    {
                        _s.PendingSearchStep = false;
                        _ = RustHost.ChatLogRunSearchStep();
                        RustHost.ChatLogViewMeta(out _, out _, out _, out _, out busy);
                        steps++;
                        if (_s.Win.AllSessions && (!busy || (steps & 7) == 0))
                        {
                            List<ChatLogSessionEntry> list = RustHost.ChatLogSessionsSnapshot();
                            lock (_s.SnapGate) _s.ReadySessions = list;
                        }
                        if (steps == 1)
                        {
                            List<string> speakers = RustHost.ChatLogSpeakersSnapshot();
                            lock (_s.SnapGate) _s.ReadySpeakers = speakers;
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                if (_s.Faults++ == 0)
                    try { _s.Log?.Info($"ChatLogService: search fault ({ex.GetType().Name})"); } catch { }
            }
        }
    }

    private static void OnFrame()
    {
        if (!string.Equals(_s.LastLogsDir, UserFolders.Logs, StringComparison.Ordinal))
            SyncConfig();

        bool inModule = GameGate.InModule;
        if (inModule && !_s.WasInModule)
        {
            _s.WasInModule = true;
            _s.LastServer = PlayerIdentity.ServerName();
            _s.LastChar = PlayerIdentity.CharacterName();
            _s.LastAreaId = 0;
            _s.LastAreaPtr = IntPtr.Zero;
            _s.LastAreaNameBuf = IntPtr.Zero;
            _s.LastAreaNameLen = 0;
            _s.NextIdentityPollTick = Stopwatch.GetTimestamp() + Stopwatch.Frequency;
            RustHost.ChatLogSessionBegin(_s.LastServer, _s.LastChar, RustChatLogStamp.Now());
            if (ChatLogKnobs.Dir.V.Length > 0 && ChatLogKnobs.Enabled.V)
            {
                _s.PendingDirCheck = true;
                _s.SearchWake.Set();
            }
        }
        else if (!inModule && _s.WasInModule)
        {
            _s.WasInModule = false;
            _s.LastServer = "";
            _s.LastChar = "";
            _s.LastAreaId = 0;
            _s.LastAreaPtr = IntPtr.Zero;
            _s.LastAreaNameBuf = IntPtr.Zero;
            _s.LastAreaNameLen = 0;
            RustHost.ChatLogSessionEnd(RustChatLogStamp.Now());
            _s.IoWake.Set();
        }
        else if (inModule)
        {
            long nowTick = Stopwatch.GetTimestamp();
            if (nowTick >= _s.NextIdentityPollTick)
            {
                _s.NextIdentityPollTick = nowTick + Stopwatch.Frequency;
                string srv = PlayerIdentity.ServerName();
                string chr = PlayerIdentity.CharacterName();
                if (!string.Equals(srv, _s.LastServer, StringComparison.Ordinal)
                    || !string.Equals(chr, _s.LastChar, StringComparison.Ordinal))
                {
                    // A server may rename a character at any time (a public descriptor), so a new name is never a
                    // new session: playing another character means leaving the module first.
                    _s.LastServer = srv;
                    _s.LastChar = chr;
                    RustHost.ChatLogSessionIdentity(srv, chr);
                }
            }
            if (ChatLogKnobs.Areas.V) PollAreaChange();
        }

        if (GameGate.InGame && Volatile.Read(ref _s.PlayerLine) != null
            && Interlocked.Exchange(ref _s.PlayerLine, null) is { } said)
            Notice.Show(_s.Log, said);

        if (_s.OpenWanted)
        {
            _s.OpenWanted = false;
            if (Visible) OpenNow();
        }

        // Drain completed background snapshots when window is open.
        List<ChatLogSessionEntry>? sess = null;
        List<string>? spk = null;
        lock (_s.SnapGate)
        {
            if (_s.ReadySessions != null) { sess = _s.ReadySessions; _s.ReadySessions = null; }
            if (_s.ReadySpeakers != null) { spk = _s.ReadySpeakers; _s.ReadySpeakers = null; }
        }
        lock (_s.UiGate)
        {
            if (sess != null) _s.Win.SetSessions(sess);
            if (spk != null) _s.Win.SetSpeakers(spk);
            if (_s.Win.Open)
            {
                _s.Win.SyncViewMeta();
                SyncRect(_s.HostWin);
                SyncKeyboardLocked(_s.HostWin);
            }
        }
    }

    private static void PollAreaChange()
    {
        IntPtr appPtr = PlayerIdentity.App();
        if (appPtr == IntPtr.Zero) return;
        var app = new CClientExoApp(appPtr);
        CNWCModule mod = app.GetModule();
        if (mod.IsNull) return;
        CNWCArea area = mod.CurrentArea;
        if (area.IsNull) return;

        uint areaId = area.Id;
        if (areaId == 0 || areaId == ObjectInvalid) return;
        ref ExoStringRec nameRec = ref area.Name;
        bool idChanged = areaId != _s.LastAreaId || area.Ptr != _s.LastAreaPtr;
        bool nameChanged = (IntPtr)nameRec.Buf != _s.LastAreaNameBuf || nameRec.Len != _s.LastAreaNameLen;
        if (!idChanged && !nameChanged) return;

        _s.LastAreaId = areaId;
        _s.LastAreaPtr = area.Ptr;
        _s.LastAreaNameBuf = (IntPtr)nameRec.Buf;
        _s.LastAreaNameLen = nameRec.Len;

        string areaName = nameRec.Text;
        if (string.IsNullOrWhiteSpace(areaName)) return;
        RustHost.ChatLogPushArea(Native.EngineText(areaName).Trim(), RustChatLogStamp.Now());
    }

    private static void OpenNow()
    {
        Window? w = _s.HostWin;
        if (w == null) return;
        if (KnobPanelService.IsOpen) KnobPanelService.Close();
        float vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280f;
        float vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720f;
        lock (_s.UiGate)
        {
            RequestFaces(vw, vh);
            bool placed = ChatLogKnobs.Placement.IsPlaced;
            float? sx = placed ? ChatLogKnobs.Placement.X.V : null;
            float? sy = placed ? ChatLogKnobs.Placement.Y.V : null;
            float? sw = placed ? ChatLogKnobs.Placement.W?.V : null;
            float? sh = placed ? ChatLogKnobs.Placement.H?.V : null;
            _s.Win.OpenAt(vw, vh, ChatLogKnobs.Scale.V, ChatLogKnobs.Opacity.V, _s.BodyFace, _s.SmallFace, sx, sy, sw, sh, _s.BodyPx);
            if (placed)
            {
                ChatLogKnobs.Placement.EnsureAnchored((int)vw, (int)vh, _s.Win.W, _s.Win.H);
                ChatLogKnobs.Placement.ResolvePosition((int)vw, (int)vh, _s.Win.W, _s.Win.H,
                    _s.Win.X, _s.Win.Y, out float rx, out float ry);
                _s.Win.X = rx;
                _s.Win.Y = ry;
                _s.Win.Rebase(vw, vh, ChatLogKnobs.Scale.V, ChatLogKnobs.Opacity.V, _s.BodyFace, _s.SmallFace, _s.BodyPx);
            }
            _s.Win.PushQueryToRust();
            SyncRect(w);
            SyncKeyboardLocked(w);
        }
        UiHost.BringToFront(w);
    }

    private static void RequestFaces(float vpW, float vpH)
    {
        float scale = ChatLogKnobs.Scale.V;
        float uiScale = Metrics.GameUiScale;
        LogBrowserWindow.FitFacePx(vpW, vpH, uiScale * scale, out float wantBody, out float wantSmall);
        if (_s.BodyPx > 0f && _s.BodyPx != wantBody && _s.BodyPx != wantSmall)
            TextRig.ReleaseFace(_s.BodyPx, FaceOwner);
        if (_s.SmallPx > 0f && _s.SmallPx != _s.BodyPx && _s.SmallPx != wantBody && _s.SmallPx != wantSmall)
            TextRig.ReleaseFace(_s.SmallPx, FaceOwner);
        _s.BodyPx = wantBody;
        _s.SmallPx = wantSmall;
        TextRig.FacePair(wantBody, wantSmall, FaceOwner, out GlyphAtlas? body, out GlyphAtlas? small, out int epoch);
        _s.BodyFace = body;
        _s.SmallFace = small;
        _s.Epoch = epoch;
        _s.LastVpW = vpW;
        _s.LastVpH = vpH;
        _s.LastScale = scale;
        _s.LastOpacity = ChatLogKnobs.Opacity.V;
        _s.LastUiScale = uiScale;
    }

    private static void RefitLocked()
    {
        float vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280f;
        float vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720f;
        float scale = ChatLogKnobs.Scale.V;
        float opacity = ChatLogKnobs.Opacity.V;
        float uiScale = Metrics.GameUiScale;
        if (_s.Epoch == TextRig.AtlasEpoch && _s.BodyFace != null
            && vw == _s.LastVpW && vh == _s.LastVpH
            && scale == _s.LastScale && opacity == _s.LastOpacity && uiScale == _s.LastUiScale)
            return;

        bool vpChanged = vw != _s.LastVpW || vh != _s.LastVpH;
        LogBrowserWindow.FitFacePx(vw, vh, uiScale * scale, out float wantBody, out float wantSmall);
        if (_s.Epoch != TextRig.AtlasEpoch || _s.BodyFace == null || wantBody != _s.BodyPx || wantSmall != _s.SmallPx)
            RequestFaces(vw, vh);
        else
        {
            _s.LastVpW = vw;
            _s.LastVpH = vh;
            _s.LastScale = scale;
            _s.LastOpacity = opacity;
            _s.LastUiScale = uiScale;
        }
        if (vpChanged && ChatLogKnobs.Placement.IsPlaced && !_s.Win.Frame.Active)
        {
            ChatLogKnobs.Placement.EnsureAnchored((int)vw, (int)vh, _s.Win.W, _s.Win.H);
            ChatLogKnobs.Placement.ResolvePosition((int)vw, (int)vh, _s.Win.W, _s.Win.H,
                _s.Win.X, _s.Win.Y, out float rx, out float ry);
            _s.Win.X = rx;
            _s.Win.Y = ry;
        }
        _s.Win.Rebase(vw, vh, scale, opacity, _s.BodyFace, _s.SmallFace, _s.BodyPx);
        SyncRect(_s.HostWin);
    }

    private static void SyncRect(Window? w)
    {
        if (w == null) return;
        w.Layer = !GameGate.InModule || ChatLogKnobs.AboveNui.V ? UiLayer.AboveNui : UiLayer.BelowNui;
        w.X = _s.Win.X;
        w.Y = _s.Win.Y;
        w.W = _s.Win.W;
        w.H = _s.Win.H;
    }

    private static void SyncKeyboardLocked(Window? w)
    {
        if (w == null || !_s.Win.Open) return;
        w.SuppressChords = true;
        bool wantKb = _s.Win.WantsKeyboard;
        if (w.WantsKeyboard != wantKb) UiHost.RequestKeyboard(w, wantKb);
    }

    private static Window NewHostWindow()
    {
        Window w = null!;
        w = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.BelowNui,
            Focusable = false,
            CapturesPointer = true,
            RaiseOnPress = true,
            AboveScreenFade = true,
            DrawContent = Draw,
            HitTestOverride = static (px, py) =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && _s.Win.Contains(px, py);
            },
            EscArea = static () =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible ? (_s.Win.X, _s.Win.Y, _s.Win.W, _s.Win.H) : null;
            },
            PopupOpen = static () =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && (_s.Win.Moving || _s.Win.HasOverlay);
            },
            OnMouseButton = (down, button, x, y) =>
            {
                _s.LastMouseX = x;
                _s.LastMouseY = y;
                if (!down)
                {
                    lock (_s.UiGate) return _s.Win.MouseUp();
                }
                int mods = EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;
                bool handled;
                bool moving;
                bool textEdit;
                lock (_s.UiGate)
                {
                    if (!_s.Win.Open || !Visible) return false;
                    RefitLocked();
                    handled = _s.Win.MouseDown(x, y, button, mods, UiHost.Clicks);
                    moving = _s.Win.Moving;
                    textEdit = _s.Win.TextEditing;
                    SyncRect(w);
                    SyncKeyboardLocked(w);
                }
                if (textEdit && EngineFn.SdlStartTextInput != null)
                    EngineFn.SdlStartTextInput();
                if (moving && WindowSnap.EdgeThresh > 0f)
                {
                    NuiSnapRect[] rects = _s.Win.Frame.GatherSnapRects();
                    lock (_s.UiGate) _s.Win.SetSnapRects(rects);
                }
                return handled;
            },
            OnMouseMotion = (x, y) =>
            {
                _s.LastMouseX = x;
                _s.LastMouseY = y;
                lock (_s.UiGate)
                {
                    if (!_s.Win.Open || !Visible) return false;
                    bool r = _s.Win.MouseMove(x, y);
                    if (_s.Win.Moving) SyncRect(w);
                    return r && _s.Win.Open;
                }
            },
            OnMouseWheel = dy =>
            {
                float mx = _s.LastMouseX;
                float my = _s.LastMouseY;
                if (RustHost.UiMouseState(out int sx, out int sy))
                {
                    mx = sx;
                    my = sy;
                }
                lock (_s.UiGate)
                {
                    if (!_s.Win.Open || !Visible) return false;
                    return _s.Win.MouseWheel(mx, my, dy);
                }
            },
            OnKey = (sdlKey, sdlMods) =>
            {
                bool textEdit;
                lock (_s.UiGate)
                {
                    if (!_s.Win.Open || !Visible) return false;
                    _ = _s.Win.KeyDown(sdlKey, sdlMods);
                    textEdit = _s.Win.TextEditing;
                    SyncKeyboardLocked(w);
                }
                if (textEdit && EngineFn.SdlStartTextInput != null)
                    EngineFn.SdlStartTextInput();
                return true;
            },
            OnText = payload =>
            {
                if (payload == IntPtr.Zero) return;
                string? s = Marshal.PtrToStringUTF8(payload);
                if (string.IsNullOrEmpty(s)) return;
                lock (_s.UiGate)
                {
                    if (!_s.Win.Open || !Visible || !_s.Win.TextEditing) return;
                    _s.Win.TextInput(s);
                }
            },
            OnFocusLost = static () =>
            {
                lock (_s.UiGate) _s.Win.FocusLost();
            },
        };
        return w;
    }

    private static void Draw()
    {
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready) return;
        if (!Visible) return;

        VertexBatch? b = null;
        GlyphAtlas? body = null;
        bool hasOverlay = false;
        int pcx = 0, pcy = 0, pcw = 0, pch = 0;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open) return;
            RefitLocked();
            body = _s.Win.Body;
            if (body == null) return;
            b = _s.Batch ??= new VertexBatch(body.SolidU, body.SolidV);
            Skin? skin = _s.Skin.Begin(_s.Log);
            _ = _s.Win.Emit(b, skin);
            skin?.Flush();
            _s.DrawPortraitsBuf.Clear();
            List<LogBrowserWindow.PortraitDraw> srcPortraits = _s.Win.Portraits;
            for (int i = 0; i < srcPortraits.Count; i++)
                _s.DrawPortraitsBuf.Add(srcPortraits[i]);
            _s.Win.MessageClipRect(out pcx, out pcy, out pcw, out pch);
            hasOverlay = _s.Win.HasOverlay;
        }
        if (b != null && b.VertexCount > 0)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);

        if (_s.DrawPortraitsBuf.Count > 0 && pcw > 0 && pch > 0)
        {
            for (int i = 0; i < _s.DrawPortraitsBuf.Count; i++)
            {
                LogBrowserWindow.PortraitDraw p = _s.DrawPortraitsBuf[i];
                TextRig.DrawPortrait(p.Resref, p.X, p.Y, p.W, p.H, p.Alpha, clip: true, pcx, pcy, pcw, pch);
            }
        }

        if (!hasOverlay || body == null) return;
        VertexBatch? ob = null;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !_s.Win.HasOverlay) return;
            ob = _s.OverlayBatch ??= new VertexBatch(body.SolidU, body.SolidV);
            ob.Reset(body.SolidU, body.SolidV);
            Skin? skin = _s.Skin.Begin(_s.Log);
            _s.Win.EmitOverlay(ob, skin);
            skin?.Flush();
        }
        if (ob != null && ob.VertexCount > 0)
            TextRig.DrawBatch(ob.AsSpan(), ob.VertexCount);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustLogIngest(byte* rawPtr, nuint rawLen, uint engineChannel, uint channel, int minor,
                                        uint playerId, int hasPortrait, byte* portraitPtr, nuint portraitLen)
    {
        try
        {
            if (!ChatLogKnobs.Enabled.V) return;
            string raw = RustHost.ReadLatin1Bytes(rawPtr, rawLen);
            if (raw.Length > MaxIngestChars) raw = raw[..MaxIngestChars];
            raw = Native.EngineText(raw);

            string portraitRef = hasPortrait != 0 ? RustHost.ReadAsciiBytes(portraitPtr, portraitLen) : "";
            uint? localId = ResolveLocalPlayerId();
            bool isSelf = localId.HasValue && playerId == localId.Value;
            string tellRecip = (channel & TellFlag) != 0 && isSelf ? RustHost.ChatTellPeekEcho(raw) : "";
            string speaker = hasPortrait != 0 || (channel & TellFlag) != 0 ? ResolvePlayerName(playerId) : "";

            RustHost.ChatLogPushLine(channel, raw, speaker, tellRecip, isSelf, portraitRef, RustChatLogStamp.Now());
            if (Interlocked.Increment(ref _s.PendingLines) >= FlushWakeThreshold)
            {
                Interlocked.Exchange(ref _s.PendingLines, 0);
                _s.IoWake.Set();
            }
        }
        catch (Exception ex)
        {
            if (_s.Faults++ == 0)
                try { _s.Log?.Info($"ChatLogService: ingest fault ({ex.GetType().Name})"); } catch { }
        }
    }

    private static uint? ResolveLocalPlayerId()
    {
        IntPtr lp = PlayerIdentity.LocalPlayer();
        if (lp == IntPtr.Zero) return null;
        uint id = new CNWCPlayer(lp).PlayerId;
        return id == uint.MaxValue ? null : id;
    }

    private static string ResolvePlayerName(uint playerId) => RustHost.ReadRosterPlayerName(playerId);

    private sealed class ChatLogChord : IChordConsumer
    {
        public int Priority => 40;
        public bool WantsKey(int key)
            => Visible && !Native.ModalPanelUp() && _s.KeyCode != 0 && _s.KeyCode == key;

        public void Fire(uint key, int sdlMods)
        {
            if (_s.KeyCode > 0 && key == (uint)_s.KeyCode && KeyNames.ModsMatch(sdlMods, _s.KeyMods))
                ToggleOpen();
        }

        public void FireMouse(int button, int sdlMods)
        {
            if (_s.KeyCode < 0 && -button == _s.KeyCode && KeyNames.ModsMatch(sdlMods, _s.KeyMods))
                ToggleOpen();
        }
    }
}
