using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Services.NuiItems;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>
/// Managed shell for the Rust Multi-Source Mod &amp; Asset Manager (<c>cx_host::services::workshop</c>):
/// wires <see cref="WorkshopKnobs"/>, hosts the <see cref="WorkshopWindow"/> RimWorld-style Mod Manager
/// in <see cref="UiHost"/>, registers the <c>/mods</c> command, polls Dev hot-reload events and
/// dispatches Alloy/engine cache invalidations, runs background Steam Web API metadata fetches, clears
/// <see cref="ResLocate"/> cached paths on reload, and provides an off-device <see cref="SelfCheck"/> suite.
/// </summary>
public sealed unsafe class WorkshopService : IExtenderService
{
    private const string FaceOwner = "workshop";
    private const int MaxHotReloadChunks = 64;
    private const int RefreshAllEngineTexThreshold = 256;

    private sealed class WorkshopState
    {
        public ExtenderLog? Log;
        public readonly object UiGate = new();
        public readonly WorkshopWindow Win = new();
        public readonly WorkshopMetadataFetcher Fetcher = new();
        public Window? HostWin;
        public Window? ModsIconWin;
        public Window? ToastWin;
        public VertexBatch? Batch;
        public VertexBatch? IconBatch;
        public VertexBatch? ToastBatch;
        public readonly MenuModsIcon ModsIcon = new();
        public readonly Tooltip ModsIconTip = new();
        public WorkshopSnapshotData? CachedSnapshot;
        public volatile bool SnapshotDirty = true;
        public volatile bool WinRelayoutDirty = true;
        public volatile bool PendingApply;
        public bool AutoFetchStarted;
        public volatile bool OpenWanted;
        public float FacePx, SmallPx, IconFacePx;
        public int Epoch = -1, IconEpoch = -1, ToastEpoch = -1;
        public GlyphAtlas? BodyFace, SmallFace, IconFace, ToastBodyFace, ToastSmallFace;
        public long IconLastTick;
        public int ToastPressedBtn;
        public volatile bool ToastHit;
        public int LastShaderReloadGen;
        public bool WasInModule, WasAtMenu;
        public bool EngineTexRefreshAllPending;
        public readonly HashSet<string> PendingEngineTex = new(StringComparer.OrdinalIgnoreCase);
        public readonly byte[] HotReloadScratch = new byte[128 * 1024];
        public readonly List<HotReloadItem> ReloadBatch = new(64);
        public readonly HashSet<string> ReloadTex = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<string> ReloadMtr = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<string> ReloadShd = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<string> ReloadMdl = new(StringComparer.OrdinalIgnoreCase);
        public readonly object WatchGate = new();
        public System.Threading.Thread? WatchThread;
        public volatile bool StopWatch;
    }

    private static readonly WorkshopState _s = new();

    private static bool Visible => GameGate.InGame || GameGate.AtMainMenu || GameGate.OptionsOpen;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _ = WorkshopKnobs.G;
        WorkshopKnobs.G.Status = RustHost.WorkshopReportText;
        KnobSurface.Note(RustHost.WorkshopStatusLine);

        _s.Win.Log = log;
        _s.Win.SnapshotProvider = GetSnapshot;
        _s.Win.ReportProvider = RustHost.WorkshopReportText;
        _s.Win.FetchStatusProvider = _s.Fetcher.SnapshotStatus;
        _s.Win.OnToggleModUid = static (tier, uid, enabled) =>
        {
            if (RustHost.WorkshopSetModEnabledUid(tier, uid, enabled))
                _s.SnapshotDirty = true;
        };
        _s.Win.OnActivateModUidAt = static (tier, uid, targetIdx) =>
        {
            if (RustHost.WorkshopActivateModUidAt(tier, uid, targetIdx))
                _s.SnapshotDirty = true;
        };
        _s.Win.OnSetTitleUid = static (uid, title) =>
        {
            if (RustHost.WorkshopSetModTitleUid(uid, title))
                _s.SnapshotDirty = true;
        };
        _s.Win.OnSetTierAllEnabled = static (tier, enabled) =>
        {
            if (RustHost.WorkshopSetTierAllEnabled(tier, enabled))
                _s.SnapshotDirty = true;
        };
        _s.Win.OnSetPriority = static prio => WorkshopKnobs.Priority.Set(prio);
        _s.Win.OnSetDevPriority = static prio => WorkshopKnobs.DevPriority.Set(prio);
        _s.Win.OnResetTierOrder = static tier =>
        {
            if (RustHost.WorkshopResetTierOrder(tier))
                _s.SnapshotDirty = true;
        };
        _s.Win.OnAutoSortTier = static tier =>
        {
            if (RustHost.WorkshopAutoSortTier(tier, out string note))
                _s.SnapshotDirty = true;
            if (!string.IsNullOrEmpty(note))
                HudToast.Push("Auto-Sort Complete", note, ToastKind.Info);
        };
        _s.Win.OnSetDevMasterOff = static off =>
        {
            if (RustHost.WorkshopSetDevMasterOff(off))
                _s.SnapshotDirty = true;
            HudToast.Push(
                off ? "Dev Tier Paused" : "Dev Tier Enabled",
                off ? "All Dev packages muted (order preserved)" : "Development packages re-enabled",
                off ? ToastKind.Warn : ToastKind.Success);
        };
        _s.Win.OnCreateManifest = static uid =>
        {
            if (RustHost.WorkshopCreateManifestUid(uid))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Manifest Created", "Starter cx-mod.toml written for " + uid, ToastKind.Success);
                return true;
            }
            HudToast.Push("Manifest Failed", "Could not write cx-mod.toml for " + uid, ToastKind.Warn);
            return false;
        };
        _s.Win.OnSelectProfile = static name =>
        {
            if (RustHost.WorkshopSelectProfile(name))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Profile Switched", "Active profile: " + name, ToastKind.Info);
            }
        };
        _s.Win.OnCreateProfile = static (name, clone) =>
        {
            if (RustHost.WorkshopCreateProfile(name, clone))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Profile Created", name, ToastKind.Success);
                return true;
            }
            HudToast.Push("Profile Failed", "Could not create profile: " + name, ToastKind.Warn);
            return false;
        };
        _s.Win.OnDeleteProfile = static name =>
        {
            if (RustHost.WorkshopDeleteProfile(name))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Profile Deleted", name, ToastKind.Info);
            }
        };
        _s.Win.OnExportProfile = RustHost.WorkshopExportProfile;
        _s.Win.OnImportProfile = static code =>
        {
            bool ok = RustHost.WorkshopImportProfile(code, out string msg);
            if (ok) _s.SnapshotDirty = true;
            if (!string.IsNullOrEmpty(msg))
                HudToast.Push(ok ? "Profile Imported" : "Import Failed", msg, ok ? ToastKind.Success : ToastKind.Warn);
            return ok;
        };
        _s.Win.OnReadClipboard = ReadClipboardText;
        _s.Win.OnAddLink = static (tier, path) =>
        {
            if (RustHost.WorkshopAddLink(tier, path))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Folder Linked", path, ToastKind.Success);
                return true;
            }
            HudToast.Push("Link Failed", "Check folder exists: " + path, ToastKind.Warn);
            return false;
        };
        _s.Win.OnRemoveLink = static uid =>
        {
            if (RustHost.WorkshopRemoveLink(uid))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Folder Unlinked", uid, ToastKind.Info);
            }
        };
        _s.Win.OnSetHotReload = static on => WorkshopKnobs.DevWatch.Set(on);
        _s.Win.OnForceDevReload = static () =>
        {
            byte rc = RustHost.WorkshopForceDevReload();
            _s.SnapshotDirty = true;
            if (rc == 1)
                HudToast.Push("Dev Reload Triggered", "Scanning & refreshing Dev packages", ToastKind.Info);
        };
        _s.Win.OnAddSeparator = static (tier, title, color) =>
        {
            int at = 0;
            string sepUid = RustHost.WorkshopAddSeparator(tier, title, color, at);
            if (!string.IsNullOrEmpty(sepUid))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Separator Created", title, ToastKind.Success);
            }
        };
        _s.Win.OnRemoveSeparator = static (tier, uid) =>
        {
            if (RustHost.WorkshopRemoveSeparator(tier, uid))
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Separator Removed", "Contained mods remain active", ToastKind.Info);
            }
        };
        _s.Win.OnSetSeparatorCollapsed = static (_, uid, collapsed) =>
        {
            if (RustHost.WorkshopSetSeparatorCollapsed(uid, collapsed))
                _s.SnapshotDirty = true;
        };
        _s.Win.OnSetSeparatorColor = static (_, uid, color) =>
        {
            if (RustHost.WorkshopSetSeparatorColor(uid, color))
                _s.SnapshotDirty = true;
        };
        _s.Win.OnDisableModsBatch = static (tier, uids) =>
        {
            int count = 0;
            foreach (string u in uids)
            {
                if (RustHost.WorkshopSetModEnabledUid(tier, u, false))
                    count++;
            }
            if (count > 0)
            {
                _s.SnapshotDirty = true;
                HudToast.Push("Section Disabled", $"Deactivated {count} package(s)", ToastKind.Info);
            }
        };
        _s.Win.OnSetFilePin = static (tier, bucket, file, target) =>
        {
            if (!RustHost.WorkshopSetFilePin(tier, bucket, file, target)) return;
            _s.SnapshotDirty = true;
            HudToast.Push(
                "File Pin Set",
                tier == 1 ? $"{file} pinned (applying live)" : $"{file} pinned — click Apply & Refresh",
                ToastKind.Info);
        };
        _s.Win.OnClearFilePin = static (tier, bucket, file) =>
        {
            if (!RustHost.WorkshopClearFilePin(tier, bucket, file)) return;
            _s.SnapshotDirty = true;
            HudToast.Push("File Pin Cleared", $"{file} returned to load order", ToastKind.Info);
        };
        _s.Win.OnClearAllFilePins = static () =>
        {
            if (!RustHost.WorkshopClearAllFilePins()) return;
            _s.SnapshotDirty = true;
            HudToast.Push("All File Pins Cleared", "All overlaps returned to load order", ToastKind.Info);
        };
        _s.Win.OnTestToast = static () =>
            HudToast.Push("HUD Toast Ready", "Live reloads, shader errors & mod actions appear here", ToastKind.Success);
        _s.Win.OnRefresh = RefreshNow;
        _s.Win.OnFetchMetadata = static () => StartMetadataFetch(includeCached: true);
        _s.Win.OnCopyText = static text =>
        {
            if (!string.IsNullOrEmpty(text))
                SelectableText.Copy(text);
        };

        CommandRegistry.Global.Register(
            "/mods",
            "Open Mod & Asset Manager (subcommands: dev [on|off], reload, refresh, profile <name>, status)",
            HandleModsCommand,
            exempt: false);

        PushConfig();
        string cfgDir = EngineLink.InClient() ? (Path.GetDirectoryName(Settings.Path) ?? "") : "";
        _ = RustHost.WorkshopInit(hooks, cfgDir, (nint)(delegate* unmanaged[Cdecl]<void>)&OnReload);
        _s.HostWin = NewWindow();
        _s.ModsIconWin = NewModsIconWindow();
        _s.ToastWin = NewToastWindow();
        KnobPanelService.SetOpenHooks(
            beforeOpen: static () => { _s.OpenWanted = false; Close(); },
            afterOpen: static () => { if (_s.ToastWin != null) UiHost.BringToFront(_s.ToastWin); });
        FrameRegistry.Global.Register(FramePhase.Start, 5, PollHotReloadOnMain, "Workshop.hotReload", log);
        if (EngineLink.InClient())
            EnsureWatchThreadState();
    }

    private static string? HandleModsCommand(string args)
    {
        if (string.IsNullOrEmpty(args))
        {
            OpenManager();
            return null;
        }
        if (args == "dev" || args == "dev toggle")
        {
            bool next = !GetSnapshot().DevMasterOff;
            if (RustHost.WorkshopSetDevMasterOff(next))
                _s.SnapshotDirty = true;
            return next ? "Mods: ALL DEV OFF" : "Mods: Dev packages re-enabled";
        }
        if (args == "dev off")
        {
            if (RustHost.WorkshopSetDevMasterOff(true))
                _s.SnapshotDirty = true;
            return "Mods: ALL DEV OFF";
        }
        if (args == "dev on")
        {
            if (RustHost.WorkshopSetDevMasterOff(false))
                _s.SnapshotDirty = true;
            return "Mods: Dev packages re-enabled";
        }
        if (args == "reload" || args == "dev reload")
        {
            byte rc = RustHost.WorkshopForceDevReload();
            _s.SnapshotDirty = true;
            return rc == 1 ? "Mods: Dev packages reloaded live" : "Mods: Mod Manager is disabled";
        }
        if (args == "refresh")
        {
            RefreshNow();
            return "Mods: refresh requested";
        }
        if (args.StartsWith("profile ", StringComparison.Ordinal))
        {
            string target = args.Substring(8).Trim();
            if (target.Length == 0)
                return "Usage: /mods profile <name>";
            foreach (string prof in GetSnapshot().Profiles)
            {
                if (string.Equals(prof, target, StringComparison.OrdinalIgnoreCase))
                {
                    target = prof;
                    break;
                }
            }
            if (RustHost.WorkshopSelectProfile(target))
            {
                _s.SnapshotDirty = true;
                return "Mods: switched profile -> " + target;
            }
            return "Mods: profile not found: " + target;
        }
        if (args == "status")
            return RustHost.WorkshopStatusLine();

        return "Usage: /mods [dev [on|off]|reload|refresh|profile <name>|status]";
    }

    private static void EnsureWatchThreadState()
    {
        bool want = EngineLink.InClient() && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.DevWatch.V;
        lock (_s.WatchGate)
        {
            if (want)
            {
                _s.StopWatch = false;
                if (_s.WatchThread != null) return;
                var t = new Thread(WatchLoop)
                {
                    IsBackground = true,
                    Name = "cx-mod-watch",
                };
                _s.WatchThread = t;
                t.Start();
            }
            else
            {
                _s.StopWatch = true;
            }
        }
    }

    private static void WatchLoop()
    {
        try
        {
            while (!_s.StopWatch && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.DevWatch.V)
            {
                byte rc = 2;
                try
                {
                    rc = RustHost.WorkshopPollDevWatchEx();
                }
                catch (Exception ex)
                {
                    _s.Log?.Info($"WorkshopService: dev watchdog error: {ex.Message}");
                }
                if (rc == 2 && !_s.StopWatch && WorkshopKnobs.DevWatch.V)
                    BlockingWait.Sleep(250, "dev mod hot-reload fallback");
            }
        }
        finally
        {
            lock (_s.WatchGate)
            {
                if (ReferenceEquals(_s.WatchThread, Thread.CurrentThread))
                    _s.WatchThread = null;
                if (!_s.StopWatch && EngineLink.InClient() && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.DevWatch.V
                    && _s.WatchThread == null)
                {
                    var t = new Thread(WatchLoop)
                    {
                        IsBackground = true,
                        Name = "cx-mod-watch",
                    };
                    _s.WatchThread = t;
                    t.Start();
                }
            }
        }
    }

    private static string ReadClipboardText()
    {
        if (EngineFn.SdlGetClipboardText == null) return "";
        IntPtr p = EngineFn.SdlGetClipboardText();
        if (p == IntPtr.Zero) return "";
        string text = Marshal.PtrToStringUTF8(p) ?? "";
        if (EngineFn.SdlFree != null) EngineFn.SdlFree(p);
        return text;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnReload()
    {
        ResLocate.ClearPaths();
        _s.SnapshotDirty = true;
    }

    internal static void PushConfig()
    {
        RustHost.WorkshopConfigureExt(
            WorkshopKnobs.Enabled.Boot,
            WorkshopKnobs.Priority.V,
            WorkshopKnobs.DevPriority.V,
            WorkshopKnobs.Recursive.V,
            WorkshopKnobs.DevWatch.V,
            WorkshopKnobs.Path.Boot);
        _s.SnapshotDirty = true;
        EnsureWatchThreadState();
    }

    internal static void OpenManager()
    {
        _s.SnapshotDirty = true;
        _s.OpenWanted = true;
    }

    internal static void RefreshNow()
    {
        byte rc = RustHost.WorkshopRequestReload();
        _s.SnapshotDirty = true;
        if (rc == 0)
            HudToast.Push("Mod Manager Disabled", "Enable it in Settings and restart to mount mods", ToastKind.Warn);
        else if (rc == 1)
            HudToast.Push("Mod Refresh Requested", "Rescanning all mod sources & visual caches", ToastKind.Info);
    }

    private static void StartMetadataFetch(bool includeCached, bool isAuto = false)
    {
        _s.Fetcher.Start(includeCached, _s.Log, (updated, statusMsg) =>
        {
            _s.SnapshotDirty = true;
            if (updated > 0)
                HudToast.Push("Steam Metadata Updated", statusMsg, ToastKind.Info);
            else if (!isAuto)
                HudToast.Push("Steam Metadata", statusMsg,
                    statusMsg.Contains("failed", StringComparison.OrdinalIgnoreCase)
                    || statusMsg.Contains("unavailable", StringComparison.OrdinalIgnoreCase)
                        ? ToastKind.Warn : ToastKind.Info);
        });
    }

    private static WorkshopSnapshotData GetSnapshot()
    {
        if (_s.SnapshotDirty || _s.CachedSnapshot == null)
        {
            WorkshopSnapshotData snap = RustHost.WorkshopSnapshot();
            _s.CachedSnapshot = snap;
            _s.PendingApply = snap.PendingApply;
            _s.SnapshotDirty = false;
        }
        return _s.CachedSnapshot;
    }

    private static Window NewWindow()
    {
        Window w = null!;
        w = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.AboveNui,
            Focusable = false,
            CapturesPointer = true,
            DrawContent = Draw,
            OnMouseButton = (down, button, x, y) => OnMouseButton(w, down, button, x, y),
            OnMouseMotion = (x, y) => OnMouseMotion(w, x, y),
            OnMouseWheel = dy =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && _s.Win.MouseWheel(dy);
            },
            OnKey = (sdlKey, sdlMods) => OnKey(w, sdlKey, sdlMods),
            OnText = payload => OnText(payload),
            HitTestOverride = (px, py) =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && _s.Win.Contains(px, py);
            },
            EscArea = () =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible ? (_s.Win.X, _s.Win.Y, _s.Win.W, _s.Win.H) : null;
            },
            PopupOpen = () =>
            {
                lock (_s.UiGate) return _s.Win.Open && Visible && (_s.Win.Dragging || _s.Win.ProfileDrop.Open || _s.Win.ConflictDrop.Open || _s.Win.Tip.Alpha > 0f);
            },
        };
        return w;
    }

    private static Window NewModsIconWindow() => new(0, 0, 0, 0)
    {
        Focusable = false,
        DrawContent = DrawModsIcon,
        OnMouseButton = OnModsIconButton,
        OnMouseMotion = OnModsIconMotion,
        HitTestOverride = static (px, py) => UiHostService.GearVisible && _s.ModsIcon.Contains(px, py),
        PopupOpen = static () => UiHostService.GearVisible && _s.ModsIconTip.Alpha > 0f,
    };

    private static Window NewToastWindow() => new(0, 0, 0, 0)
    {
        Layer = UiLayer.Popup,
        Focusable = false,
        CapturesPointer = true,
        HitTestOverride = static (px, py) =>
        {
            bool hit = HudToast.Contains(px, py);
            _s.ToastHit = hit;
            return hit;
        },
        OnMouseButton = OnToastButton,
        OnMouseMotion = OnToastMotion,
        OnMouseWheel = static _ => _s.ToastHit,
        DrawContent = DrawToasts,
    };

    private static bool OnModsIconButton(bool down, int button, int x, int y)
    {
        if (!UiHostService.GearVisible || !_s.ModsIcon.Contains(x, y)) return false;
        if (down && button == 1)
        {
            if (KnobPanelService.IsOpen) KnobPanelService.Close();
            OpenManager();
        }
        else if (!down && button == 1 && GameGate.OptionsOpen && (_s.Win.Open || _s.OpenWanted))
        {
            UiHostService.ResumeFromOptions();
        }
        return true;
    }

    private static bool OnModsIconMotion(int x, int y)
    {
        _s.ModsIcon.Hovered = UiHostService.GearVisible && _s.ModsIcon.Contains(x, y);
        return false;
    }

    private static bool OnToastButton(bool down, int button, int x, int y)
    {
        if (!down)
        {
            if (_s.ToastPressedBtn != 0 && button == _s.ToastPressedBtn)
            {
                _s.ToastPressedBtn = 0;
                return true;
            }
            return false;
        }
        if (!HudToast.Contains(x, y))
        {
            _s.ToastPressedBtn = 0;
            return false;
        }
        _s.ToastPressedBtn = button;
        if (button == 1 || button == 3)
            HudToast.DismissAt(x, y);
        return true;
    }

    private static bool OnToastMotion(int x, int y)
    {
        HudToast.HoverAt(x, y);
        return false;
    }

    private static void DrawModsIcon()
    {
        long now = Stopwatch.GetTimestamp();
        float dt = _s.IconLastTick == 0 ? 0f : (now - _s.IconLastTick) / (float)Stopwatch.Frequency;
        _s.IconLastTick = now;

        if (!UiHostService.GearVisible)
        {
            _s.ModsIcon.Hovered = false;
            _s.ModsIcon.Bright = 0f;
            _s.ModsIconTip.Cut();
            return;
        }
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready) return;
        float px = MenuGear.FaceFor(Metrics.GameUiScale);
        if (px != _s.IconFacePx || _s.IconEpoch != TextRig.AtlasEpoch)
        {
            _s.IconFace = TextRig.BakedIconFace(px) ?? TextRig.IconFace(px);
            _s.IconFacePx = px;
            _s.IconEpoch = TextRig.AtlasEpoch;
        }
        if (_s.IconFace == null || !_s.IconFace.TryGet(MenuModsIcon.Codepoint, out Glyph g) || g.W <= 0f) return;

        (float gx, float gy, float gw, float gh) = UiHostService.GearRect;
        _s.ModsIcon.PlaceBeside(gx, gy, gw, gh, Metrics.GameUiScale, in g);
        if (_s.ModsIconWin != null)
        {
            _s.ModsIconWin.X = _s.ModsIcon.X;
            _s.ModsIconWin.Y = _s.ModsIcon.Y;
            _s.ModsIconWin.W = _s.ModsIcon.W;
            _s.ModsIconWin.H = _s.ModsIcon.H;
        }
        _s.ModsIcon.Tick(dt);

        _ = _s.IconFace.TryGet(MenuGear.DiscCodepoint, out Glyph disc);
        bool pending = _s.PendingApply;
        string tipText = pending ? "Mod Manager (pending changes)" : "Mod Manager";

        VertexBatch b = _s.IconBatch ??= new VertexBatch(_s.IconFace.SolidU, _s.IconFace.SolidV);
        b.Reset(_s.IconFace.SolidU, _s.IconFace.SolidV);
        _s.ModsIcon.Emit(b, in g, in disc, TextRig.Atlas, TextRig.ViewportW, TextRig.ViewportH, pending, tipText, _s.ModsIconTip);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static void DrawToasts()
    {
        if (!HudToast.HasActive) return;
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log)) || !TextRig.Ready) return;
        if (_s.ToastEpoch != TextRig.AtlasEpoch)
        {
            GlyphAtlas? fallback = TextRig.Atlas;
            _s.ToastBodyFace = (_s.FacePx > 0f ? TextRig.BakedFace(_s.FacePx) : null) ?? fallback;
            _s.ToastSmallFace = (_s.SmallPx > 0f ? TextRig.BakedFace(_s.SmallPx) : null) ?? _s.ToastBodyFace;
            _s.ToastEpoch = TextRig.AtlasEpoch;
        }
        GlyphAtlas? body = _s.ToastBodyFace ?? _s.BodyFace ?? TextRig.Atlas;
        if (body == null) return;
        GlyphAtlas small = _s.ToastSmallFace ?? _s.SmallFace ?? body;
        int vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280;
        int vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720;
        VertexBatch b = _s.ToastBatch ??= new VertexBatch(body.SolidU, body.SolidV);
        b.Reset(body.SolidU, body.SolidV);
        HudToast.Emit(b, body, small, vw, vh, Metrics.GameUiScale);
        if (b.VertexCount > 0)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static void OpenNow()
    {
        Window? w = _s.HostWin;
        if (w == null) return;
        if (KnobPanelService.IsOpen) KnobPanelService.Close();
        float vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280f;
        float vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720f;
        RequestFaces(vw, vh);
        _ = GetSnapshot();
        lock (_s.UiGate)
        {
            _s.WinRelayoutDirty = false;
            if (!_s.Win.Open)
                _s.Win.OpenAt(vw, vh, _s.FacePx, _s.BodyFace, _s.SmallFace);
            else
                _s.Win.Relayout();
            SyncRect(w);
        }
        UiHost.BringToFront(w);
        if (_s.ToastWin != null) UiHost.BringToFront(_s.ToastWin);
        SyncKeyboard(w);
    }

    private static void Close()
    {
        lock (_s.UiGate) _s.Win.Close();
        Window? w = _s.HostWin;
        if (w == null) return;
        w.SuppressChords = false;
        if (w.WantsKeyboard) UiHost.RequestKeyboard(w, false);
    }

    private static void RequestFaces(float vpW, float vpH)
    {
        _s.Win.FitFacePx(vpW, vpH, Metrics.GameUiScale, out float bodyPx, out float smallPx);
        if (_s.FacePx > 0f && _s.FacePx != bodyPx && _s.FacePx != smallPx)
            TextRig.ReleaseFace(_s.FacePx, FaceOwner);
        if (_s.SmallPx > 0f && _s.SmallPx != _s.FacePx && _s.SmallPx != bodyPx && _s.SmallPx != smallPx)
            TextRig.ReleaseFace(_s.SmallPx, FaceOwner);
        _s.FacePx = bodyPx;
        _s.SmallPx = smallPx;
        _s.BodyFace = TextRig.Face(_s.FacePx, FaceOwner) ?? TextRig.Atlas;
        _s.SmallFace = TextRig.Face(_s.SmallPx, FaceOwner) ?? _s.BodyFace;
        _s.Epoch = TextRig.AtlasEpoch;
    }

    private static void SyncRect(Window? w)
    {
        if (w == null) return;
        w.X = _s.Win.X;
        w.Y = _s.Win.Y;
        w.W = _s.Win.W;
        w.H = _s.Win.H;
    }

    private static void SyncKeyboard(Window? w)
    {
        bool open;
        lock (_s.UiGate) open = _s.Win.Open;
        if (w == null || !open) return;
        w.SuppressChords = true;
        if (!w.WantsKeyboard) UiHost.RequestKeyboard(w, true);
    }

    private static void Refit()
    {
        int vpW = TextRig.ViewportW, vpH = TextRig.ViewportH;
        float vw, vh, wantBody, wantSmall;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open) return;
            vw = vpW > 0 ? vpW : _s.Win.VpW;
            vh = vpH > 0 ? vpH : _s.Win.VpH;
            _s.Win.FitFacePx(vw, vh, Metrics.GameUiScale, out wantBody, out wantSmall);
            bool face = wantBody != _s.FacePx || wantSmall != _s.SmallPx;
            bool vp = vpW > 0 && (vpW != (int)_s.Win.VpW || vpH != (int)_s.Win.VpH);
            if (!face && !vp) return;
        }
        bool needFace = wantBody != _s.FacePx || wantSmall != _s.SmallPx;
        if (needFace) RequestFaces(vw, vh);
        lock (_s.UiGate)
        {
            if (!_s.Win.Open) return;
            _s.Win.Rebase(vw, vh, _s.FacePx, _s.BodyFace, _s.SmallFace);
            SyncRect(_s.HostWin);
        }
    }

    private static bool OnMouseButton(Window w, bool down, int button, int x, int y)
    {
        if (!down && _s.ToastPressedBtn == button) _s.ToastPressedBtn = 0;
        if (button != 1)
        {
            lock (_s.UiGate) return _s.Win.Open && Visible && _s.Win.Contains(x, y);
        }
        if (!down)
        {
            lock (_s.UiGate) return _s.Win.Open && Visible && _s.Win.MouseUp();
        }
        Refit();
        bool stillOpen;
        bool textEditing;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !Visible) return false;
            if (!_s.Win.MouseDown(x, y, UiHost.Clicks)) return false;
            stillOpen = _s.Win.Open;
            textEditing = _s.Win.TextEditing;
            if (stillOpen) SyncRect(w);
        }
        if (!stillOpen) Close();
        else
        {
            SyncKeyboard(w);
            if (textEditing && EngineFn.SdlStartTextInput != null)
                EngineFn.SdlStartTextInput();
        }
        return true;
    }

    private static bool OnMouseMotion(Window w, int x, int y)
    {
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !Visible) return false;
            bool r = _s.Win.MouseMove(x, y);
            if (_s.Win.Moving) SyncRect(w);
            return r && _s.Win.Open;
        }
    }

    private static bool OnKey(Window w, uint sdlKey, int sdlMods)
    {
        bool keepOpen;
        bool textEditing;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !Visible) return false;
            keepOpen = _s.Win.KeyDown(sdlKey, sdlMods);
            textEditing = _s.Win.TextEditing;
        }
        if (!keepOpen) Close();
        else if (textEditing && EngineFn.SdlStartTextInput != null)
            EngineFn.SdlStartTextInput();
        return true;
    }

    private static void OnText(IntPtr payload)
    {
        if (payload == IntPtr.Zero) return;
        string? s = Marshal.PtrToStringUTF8(payload);
        if (string.IsNullOrEmpty(s)) return;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open || !_s.Win.TextEditing) return;
            _s.Win.TextInput(s);
        }
    }

    private static void PollHotReloadOnMain()
    {
        if (!_s.AutoFetchStarted && GameGate.AtMainMenu && WorkshopKnobs.Enabled.Boot && WorkshopKnobs.Metadata.V)
        {
            _s.AutoFetchStarted = true;
            StartMetadataFetch(includeCached: false, isAuto: true);
        }

        if (_s.OpenWanted)
        {
            _s.OpenWanted = false;
            if (Visible) OpenNow();
        }
        bool winOpen;
        lock (_s.UiGate) winOpen = _s.Win.Open;
        if (winOpen && Visible) Refit();

        if ((_s.EngineTexRefreshAllPending || _s.PendingEngineTex.Count > 0) && !TexStream.InTransition)
        {
            if (_s.EngineTexRefreshAllPending && EngineFn.AurTextureRefreshAll != null)
            {
                _s.EngineTexRefreshAllPending = false;
                _s.PendingEngineTex.Clear();
                EngineFn.AurTextureRefreshAll();
            }
            else if (_s.PendingEngineTex.Count > RefreshAllEngineTexThreshold && EngineFn.AurTextureRefreshAll != null)
            {
                _s.PendingEngineTex.Clear();
                EngineFn.AurTextureRefreshAll();
            }
            else if (_s.PendingEngineTex.Count > 0)
            {
                foreach (string tex in _s.PendingEngineTex)
                    TexStream.ResetEngineTexture(tex);
                _s.PendingEngineTex.Clear();
            }
        }

        (int shdGen, int rebuilt, int kept) = AlloyRenderer.ShaderReloadOutcome();
        if (shdGen != _s.LastShaderReloadGen)
        {
            _s.LastShaderReloadGen = shdGen;
            if (WorkshopKnobs.DevReloadToast.V)
            {
                if (kept > 0)
                    HudToast.Push("Shader Compile Error", $"{rebuilt} rebuilt, {kept} kept previous — check cx.log", ToastKind.Error, 6.0);
                else
                    HudToast.Push("Shaders Hot-Reloaded", $"{rebuilt} pipeline(s) rebuilt live", ToastKind.Success);
            }
        }

        _s.ReloadBatch.Clear();
        for (int chunk = 0; chunk < MaxHotReloadChunks; chunk++)
        {
            HotReloadItem[]? part = RustHost.WorkshopTakeHotReload(_s.HotReloadScratch);
            if (part == null || part.Length == 0) break;
            _s.ReloadBatch.AddRange(part);
        }
        if (_s.ReloadBatch.Count == 0)
        {
            if (_s.SnapshotDirty) { _ = GetSnapshot(); _s.WinRelayoutDirty = true; }
            return;
        }

        ResLocate.ClearPaths();
        _s.SnapshotDirty = true;

        _s.ReloadTex.Clear();
        _s.ReloadMtr.Clear();
        _s.ReloadShd.Clear();
        _s.ReloadMdl.Clear();

        bool fullRefresh = false;
        bool needFont = false;
        bool need2da = false;
        bool anyArchive = false;

        for (int i = 0; i < _s.ReloadBatch.Count; i++)
        {
            HotReloadItem item = _s.ReloadBatch[i];
            if (item.ResRef == "*" && string.Equals(item.Ext, "dev_refresh", StringComparison.OrdinalIgnoreCase))
            {
                fullRefresh = true;
                continue;
            }
            string ext = item.Ext.ToLowerInvariant();
            switch (ext)
            {
                case "dds":
                case "tga":
                case "png":
                case "ktx":
                case "jpg":
                case "4pc":
                case "plt":
                case "txi":
                case "bmp":
                    _s.ReloadTex.Add(item.ResRef);
                    break;
                case "mtr":
                    _s.ReloadMtr.Add(item.ResRef);
                    break;
                case "shd":
                case "glsl":
                    _s.ReloadShd.Add(item.ResRef);
                    break;
                case "mdl":
                case "pwk":
                case "dwk":
                    _s.ReloadMdl.Add(item.ResRef);
                    break;
                case "wok":
                    _s.ReloadMdl.Add(item.ResRef + ModelFeed.WokSuffix);
                    break;
                case "ttf":
                case "otf":
                case "fnt":
                case "tml":
                    needFont = true;
                    break;
                case "2da":
                    need2da = true;
                    break;
                case "hak":
                case "erf":
                    anyArchive = true;
                    break;
            }
        }

        if (fullRefresh || anyArchive)
        {
            MtrFeed.InvalidateShader(null);
            MtrFeed.CollectKnownNames(_s.ReloadMtr);
            TexRegistry.QueueResetAllLive();
            AlloyRenderer.RequestShaderReload();
            CollectAllLiveModels(_s.ReloadMdl);
            if (anyArchive)
            {
                needFont = true;
                need2da = true;
            }
        }

        if (_s.ReloadShd.Count > 0)
        {
            MtrFeed.InvalidateShader(null);
            MtrFeed.CollectMaterialsWithCustomShaders(_s.ReloadMtr);
            AlloyRenderer.RequestShaderReload();
        }

        if (_s.ReloadMtr.Count > 0)
            TexRegistry.QueueResetMany(_s.ReloadMtr);

        if (fullRefresh || anyArchive)
            OwnedTextures.InvalidateWarmAll();
        else if (_s.ReloadTex.Count > 0)
            OwnedTextures.InvalidateWarm(_s.ReloadTex);

        if (_s.ReloadTex.Count > 0)
            TexRegistry.QueueResetMany(_s.ReloadTex);

        bool wantEngineRefreshAll = fullRefresh || anyArchive || _s.ReloadTex.Count > RefreshAllEngineTexThreshold;
        bool ranEngineRefreshAll = false;
        if (wantEngineRefreshAll)
        {
            if (!TexStream.InTransition && EngineFn.AurTextureRefreshAll != null)
            {
                _s.EngineTexRefreshAllPending = false;
                _s.PendingEngineTex.Clear();
                EngineFn.AurTextureRefreshAll();
                ranEngineRefreshAll = true;
            }
            else
            {
                _s.EngineTexRefreshAllPending = true;
                if (!TexStream.InTransition)
                {
                    foreach (string uiTex in NativeChrome.Resrefs)
                        if (fullRefresh || anyArchive || _s.ReloadTex.Contains(uiTex))
                            TexStream.ResetEngineTexture(uiTex);
                }
            }
        }
        else if (_s.ReloadTex.Count > 0)
        {
            foreach (string tex in _s.ReloadTex)
            {
                if (!TexStream.ResetEngineTexture(tex))
                    _s.PendingEngineTex.Add(tex);
            }
            if (_s.PendingEngineTex.Count > RefreshAllEngineTexThreshold)
                _s.EngineTexRefreshAllPending = true;
        }

        if (_s.ReloadMtr.Count > 0 || _s.ReloadTex.Count > 0 || fullRefresh || anyArchive)
            TexRegistry.FlushResets();

        if (_s.ReloadTex.Count > 0 || _s.ReloadMtr.Count > 0)
        {
            GrassField.Rebake();
            EnvProbe.Revoke();
        }

        int modelsSwapped = _s.ReloadMdl.Count > 0 || _s.ReloadMtr.Count > 0
            ? ModelHotReload.Reload(_s.ReloadMdl, _s.ReloadMtr)
            : 0;

        if (needFont)
        {
            TextAtlas.ContentEdge();
            NuiSkinFontLoad.Reset();
            FontContent.Invalidate();
            TextFontBake.RequestRefresh();
        }
        if (need2da && !GameGate.InModule && EngineFn.RulesReloadAll != null)
        {
            IntPtr slot = Native.Sym(SymbolMap.Rules);
            IntPtr rules = slot == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)slot;
            if (rules != IntPtr.Zero)
                EngineFn.RulesReloadAll(rules);
        }

        _ = GetSnapshot();
        _s.WinRelayoutDirty = true;

        _s.Log?.Info($"WorkshopService: hot-reload dispatched {_s.ReloadBatch.Count} item(s) "
                   + $"(tex={_s.ReloadTex.Count}, mtr={_s.ReloadMtr.Count}, shd={_s.ReloadShd.Count}, "
                   + $"mdl={_s.ReloadMdl.Count}, swapped={modelsSwapped}, full={fullRefresh}, engAll={ranEngineRefreshAll})");

        if (WorkshopKnobs.DevReloadToast.V)
        {
            HotReloadItem first = _s.ReloadBatch[0];
            string suffix = need2da && GameGate.InModule ? " [2DA applies on next module load]" : "";
            ToastKind kind = need2da && GameGate.InModule ? ToastKind.Warn : ToastKind.Success;
            if (fullRefresh && _s.ReloadBatch.Count == 1)
                HudToast.Push("Dev Assets Reloaded", $"Refreshed shaders, materials & textures ({modelsSwapped} model(s)){suffix}", kind);
            else if (_s.ReloadBatch.Count == 1)
                HudToast.Push($"Reloaded {first.ResRef}.{first.Ext}", $"{first.PackageName}{suffix}", kind);
            else
                HudToast.Push($"Reloaded {_s.ReloadBatch.Count} Asset(s)", $"{first.ResRef}.{first.Ext} ({first.PackageName}) +{_s.ReloadBatch.Count - 1} more{suffix}", kind);
        }
    }

    private static void CollectAllLiveModels(HashSet<string> outModels)
    {
        for (int t = 1; t < SceneDb.Tiles.High; t++)
        {
            if (SceneDb.Tiles.LiveAt(t) && SceneDb.TileModel[t] is { Name.Length: > 0 } tm)
                outModels.Add(tm.Name);
        }
        for (int o = 1; o < SceneDb.Objects.High; o++)
        {
            if (!SceneDb.Objects.LiveAt(o)) continue;
            if (SceneDb.ObjModel[o] is { Name.Length: > 0 } om) outModels.Add(om.Name);
            if (SceneDb.ObjSeamLodModel1[o] is { Name.Length: > 0 } l1) outModels.Add(l1.Name);
            if (SceneDb.ObjSeamLodModel2[o] is { Name.Length: > 0 } l2) outModels.Add(l2.Name);
        }
    }

    private static void Draw()
    {
        if (_s.Log == null || !(NullGl.Active || Gl.Init(_s.Log))) return;

        bool inModule = GameGate.InModule, atMenu = GameGate.AtMainMenu;
        bool left = (_s.WasInModule && !inModule) || (_s.WasAtMenu && !atMenu);
        _s.WasInModule = inModule;
        _s.WasAtMenu = atMenu;

        bool winOpen;
        lock (_s.UiGate) winOpen = _s.Win.Open;
        if (!winOpen) return;
        if (left) { Close(); return; }
        if (!Visible) return;

        if (_s.SnapshotDirty)
        {
            _ = GetSnapshot();
            _s.WinRelayoutDirty = true;
        }

        VertexBatch? b = null;
        lock (_s.UiGate)
        {
            if (!_s.Win.Open) return;
            if (_s.Epoch != TextRig.AtlasEpoch)
            {
                _s.BodyFace = TextRig.BakedFace(_s.FacePx) ?? TextRig.Atlas;
                _s.SmallFace = TextRig.BakedFace(_s.SmallPx) ?? _s.BodyFace;
                _s.Win.Body = _s.BodyFace;
                _s.Win.Small = _s.SmallFace;
                _s.Epoch = TextRig.AtlasEpoch;
                _s.WinRelayoutDirty = true;
            }
            if (_s.WinRelayoutDirty)
            {
                _s.WinRelayoutDirty = false;
                _s.Win.Relayout();
            }
            _s.Win.PollAsyncStatus();

            GlyphAtlas? atlas = _s.Win.Body;
            if (atlas == null) return;
            b = _s.Batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
            b.Reset(atlas.SolidU, atlas.SolidV);
            _s.Win.Emit(b);
        }
        if (b != null)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>Off-device self-check covering CXWS v4 snapshots, Steam API helpers, multi-source Mod Manager UI, per-file conflict pins, Dev tab controls, and 0-alloc draw across all 5 views.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WorkshopService.SelfCheck");

        // 1. FFI read-only queries work cleanly off-device and decoder rejects truncated / old-version payloads.
        string status = RustHost.WorkshopStatusLine();
        string report = RustHost.WorkshopReportText();
        WorkshopSnapshotData liveSnap = RustHost.WorkshopSnapshot();
        check.Expect(status.StartsWith("Workshop:", StringComparison.Ordinal), $"status line prefix: {status}");
        check.Expect(report.Contains("Priority mode:", StringComparison.Ordinal), "report includes priority mode");
        check.Expect(liveSnap != null, "live FFI snapshot decodes cleanly");
        check.Expect(ReferenceEquals(RustHost.DecodeWorkshopSnapshot(ReadOnlySpan<byte>.Empty), WorkshopSnapshotData.Empty),
            "empty bytes decode to Empty");
        check.Expect(ReferenceEquals(RustHost.DecodeWorkshopSnapshot(new byte[] { 0x43, 0x58, 0x57, 0x53, 3, 0 }), WorkshopSnapshotData.Empty), // not-an-offset: "CXWS" v3 header bytes
            "CXWS v3 payload decodes to Empty");
        check.Expect(ReferenceEquals(RustHost.DecodeWorkshopSnapshot(new byte[] { 0x43, 0x58, 0x57, 0x53, 4, 0 }), WorkshopSnapshotData.Empty), // not-an-offset: "CXWS" v4 header bytes
            "truncated CXWS v4 payload decodes to Empty");
        check.Expect(!RustHost.WorkshopSetFilePin(0, "", "", "") && !RustHost.WorkshopClearFilePin(0, "", ""),
            "empty pin FFI arguments return false");
        check.Expect(RustHost.WorkshopIngestSteamJson(ReadOnlySpan<byte>.Empty) == 0,
            "empty Steam JSON ingest returns 0");
        check.Expect(!ModelCache.Invalidate("cx_selfcheck_nonexistent_model"),
            "ModelCache.Invalidate returns false when model is not loaded");
        check.Expect(ModelHotReload.Reload(new[] { "cx_selfcheck_nonexistent_model" }) == 0,
            "ModelHotReload.Reload returns 0 off-device for absent model");
        check.Expect(RustHost.DecodeHotReloadBatch(ReadOnlySpan<byte>.Empty) == null,
            "empty hot-reload batch decodes to null");
        var hrBuf = new List<byte> { 2, 0 };
        foreach (string s in new[] { "hero", "tga", "Dev", "modified", "chair", "mdl", "ModA", "swapped" })
        {
            byte[] utf8 = System.Text.Encoding.UTF8.GetBytes(s);
            hrBuf.Add((byte)utf8.Length);
            hrBuf.Add(0);
            hrBuf.AddRange(utf8);
        }
        HotReloadItem[]? hrDecoded = RustHost.DecodeHotReloadBatch(CollectionsMarshal.AsSpan(hrBuf));
        check.Expect(hrDecoded is { Length: 2 }
                     && hrDecoded[0].ResRef == "hero" && hrDecoded[0].Ext == "tga" && hrDecoded[0].Action == "modified"
                     && hrDecoded[1].ResRef == "chair" && hrDecoded[1].Ext == "mdl" && hrDecoded[1].Action == "swapped",
            "DecodeHotReloadBatch decodes multi-item batches accurately");

        // 2. Steam Web API request formatting, OpenSSL guard, and batching.
        check.Expect(!WorkshopSteamApi.IsHttpAvailable(true, static _ => false, null),
            "Linux HTTP guard refuses when no libssl loads");
        check.Expect(WorkshopSteamApi.IsHttpAvailable(true, static n => n == "libssl.so.3", null),
            "Linux HTTP guard accepts libssl.so.3");
        check.Expect(WorkshopSteamApi.IsHttpAvailable(false, static _ => false, null),
            "non-Linux HTTP guard always permits");

        string bodyForm = WorkshopSteamApi.BuildFormBody(new ulong[] { 10, 20 });
        check.Expect(bodyForm == "itemcount=2&publishedfileids[0]=10&publishedfileids[1]=20",
            $"form body exact ({bodyForm})");

        var manyIds = new ulong[120];
        for (int i = 0; i < manyIds.Length; i++) manyIds[i] = (ulong)(1000 + i);
        int postCalls = 0;
        int ingested = WorkshopSteamApi.FetchBatches(
            manyIds,
            _ => { postCalls++; return postCalls == 2 ? null : new byte[] { 123, 125 }; },
            _ => 50,
            null,
            out string fetchMsg);
        check.Expect(postCalls == 3 && ingested == 100 && fetchMsg.Contains("1 batch(es) failed", StringComparison.Ordinal),
            $"120 IDs split into 3 batches (calls={postCalls}, ingested={ingested}, msg={fetchMsg})");

        // 3. RimWorld-style 4-tab WorkshopWindow interaction & 0-alloc Emit proof.
        var body = new GlyphAtlas { LineHeight = 22, Ascent = 17, SpaceAdvance = 6f };
        var small = new GlyphAtlas { LineHeight = 18, Ascent = 14, SpaceAdvance = 5f };
        for (int cp = 0x20; cp < 0x180; cp++)
        {
            body.SetTestGlyph(cp, cp == ' ' ? 6f : 10f);
            small.SetTestGlyph(cp, cp == ' ' ? 5f : 8f);
        }
        body.SetTestGlyph(0x2026, 10f);
        small.SetTestGlyph(0x2026, 8f);
        foreach (int cp in new[] { 0x25B8, 0x25BE, 0x25CF, 0x2756 })
        {
            body.SetTestGlyph(cp, 12f);
            small.SetTestGlyph(cp, 10f);
        }

        // DevWatch defaults false; OwnSurface hides WorkshopKnobs from KnobPanel.
        check.Expect(!WorkshopKnobs.DevWatch.Default && WorkshopKnobs.G.OwnSurface && !KnobPanel.Shown(WorkshopKnobs.G),
            "workshop.dev_watch defaults off and OwnSurface hides WorkshopKnobs from KnobPanel");

        // HudToast push, coalescing, 4-card cap, expiry, and 0-alloc Emit.
        Func<long> prevToastClock = HudToast.Clock;
        long fakeNow = Stopwatch.Frequency * 10L;
        HudToast.Clock = () => fakeNow;
        HudToast.Clear();
        try
        {
            HudToast.Push("Reloaded test.shd", "dev_mod", ToastKind.Success);
            HudToast.Push("Reloaded test.shd", "dev_mod", ToastKind.Success);
            check.Expect(HudToast.ActiveCount == 1, $"duplicate toasts coalesce within 1.5s (count={HudToast.ActiveCount})");
            for (int i = 0; i < 5; i++)
                HudToast.Push($"Item #{i}", "detail", ToastKind.Info);
            check.Expect(HudToast.ActiveCount == HudToast.MaxVisible, $"toast stack caps at {HudToast.MaxVisible} cards (got {HudToast.ActiveCount})");

            var tvb = new VertexBatch(body.SolidU, body.SolidV);
            fakeNow += Stopwatch.Frequency / 2;
            HudToast.Emit(tvb, body, small, 1280f, 720f, 1f);
            check.Expect(tvb.VertexCount > 0, "HudToast.Emit draws active cards");
            ReadOnlySpan<float> tv = tvb.AsSpan();
            float minX = float.PositiveInfinity, maxX = float.NegativeInfinity;
            float minY = float.PositiveInfinity, maxY = float.NegativeInfinity;
            for (int i = 0; i < tv.Length; i += VertexBatch.Floats)
            {
                float vx = tv[i], vy = tv[i + 1];
                if (vx < minX) minX = vx;
                if (vx > maxX) maxX = vx;
                if (vy < minY) minY = vy;
                if (vy > maxY) maxY = vy;
            }
            check.Expect(minX >= 1280f * 0.5f && maxX <= 1280f - 16f
                         && minY >= 720f * 0.4f && maxY >= 720f - 20f && maxY <= 720f - 16f,
                $"HudToast.Emit anchors bottom-right stacking upward (x=[{minX:F1},{maxX:F1}], y=[{minY:F1},{maxY:F1}])");

            float hitX = maxX - 20f, hitY = maxY - 12f;
            check.Expect(HudToast.Contains(hitX, hitY) && !HudToast.Contains(10f, 10f),
                "HudToast hit-test matches drawn card bounds");
            check.Expect(HudToast.HoverAt(hitX, hitY), "HudToast.HoverAt highlights hovered toast card");

            long tBefore = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 100; i++)
            {
                tvb.Reset(body.SolidU, body.SolidV);
                HudToast.Emit(tvb, body, small, 1280f, 720f, 1f);
            }
            long tAlloc = GC.GetAllocatedBytesForCurrentThread() - tBefore;
            check.Expect(tAlloc == 0, $"100 consecutive HudToast.Emit frames allocate 0 bytes ({tAlloc})");

            check.Expect(HudToast.DismissAt(hitX, hitY)
                         && HudToast.ActiveCount == HudToast.MaxVisible - 1
                         && !HudToast.Contains(hitX, hitY),
                "clicking a toast dismisses only that card immediately");
            check.Expect(!HudToast.DismissAt(10f, 10f) && HudToast.ActiveCount == HudToast.MaxVisible - 1,
                "clicking outside toast cards does not dismiss anything");

            fakeNow += Stopwatch.Frequency * 10L;
            check.Expect(HudToast.ActiveCount == 0 && !HudToast.HasActive, "toasts expire after lifetime elapses");
        }
        finally
        {
            HudToast.Clear();
            HudToast.Clock = prevToastClock;
        }

        // MenuModsIcon placement right of MenuGear & 0-alloc Emit.
        var gear = new MenuGear();
        var gearGlyph = new Glyph { W = 64, H = 64, U0 = 0.1f, V0 = 0.1f, U1 = 0.2f, V1 = 0.2f, Advance = 77f };
        var modGlyph = new Glyph { W = 60, H = 60, U0 = 0.2f, V0 = 0.1f, U1 = 0.3f, V1 = 0.2f, Advance = 68f };
        var discGlyph = new Glyph { W = 24, H = 24, U0 = 0.3f, V0 = 0.1f, U1 = 0.4f, V1 = 0.2f, Advance = 24f };
        gear.Layout(1280f, 720f, 1f, gearGlyph);
        var modsIcon = new MenuModsIcon();
        modsIcon.PlaceBeside(gear.X, gear.Y, gear.W, gear.H, 1f, modGlyph);
        check.Expect(modsIcon.X >= gear.X + gear.W && !modsIcon.Contains(gear.X + 10f, gear.Y + 10f)
                     && modsIcon.Contains(modsIcon.X + 10f, modsIcon.Y + 10f),
            $"MenuModsIcon sits right of MenuGear without overlap ({modsIcon.X} >= {gear.X + gear.W})");
        var iconTip = new Tooltip();
        var ivb = new VertexBatch(body.SolidU, body.SolidV);
        modsIcon.Emit(ivb, modGlyph, discGlyph, small, 1280f, 720f, true, "Mod Manager", iconTip);
        long iBefore = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            ivb.Reset(body.SolidU, body.SolidV);
            modsIcon.Emit(ivb, modGlyph, discGlyph, small, 1280f, 720f, false, "Mod Manager", iconTip);
        }
        long iAlloc = GC.GetAllocatedBytesForCurrentThread() - iBefore;
        check.Expect(iAlloc == 0, $"100 consecutive MenuModsIcon.Emit frames allocate 0 bytes ({iAlloc})");

        // Shader reload state preservation & loose fresh-disk bypass.
        bool prevReloadWanted = Programs.State.ShaderReloadWanted;
        bool prevSpliceStale = Programs.State.SpliceStale;
        Func<string, ushort, byte[]?>? prevFreshOverride = ShaderResource.FreshLooseOverride;
        try
        {
            Programs.State.SpliceStale = false;
            AlloyRenderer.RequestShaderReload();
            check.Expect(Programs.State.ShaderReloadWanted && !Programs.State.SpliceStale,
                "RequestShaderReload arms ShaderReloadWanted without triggering SpliceStale");
            Programs.DropSpliced();
            check.Expect(Programs.State.ShaderReloadWanted,
                "Programs.DropSpliced preserves ShaderReloadWanted until VkHotReloadShaders runs");
            ShaderResource.FreshLooseOverride = static (rr, rt) => rr == "cx_sc_fresh" && rt == ShaderResource.ResTypeShd
                ? new byte[] { 1, 2, 3 }
                : null;
            byte[]? freshBlob = ShaderResource.Blob("cx_sc_fresh", ShaderResource.ResTypeShd, log);
            check.Expect(freshBlob is { Length: 3 } && freshBlob[0] == 1 && freshBlob[2] == 3,
                "ShaderResource.Blob reads fresh loose bytes before CExoResMan");
        }
        finally
        {
            ShaderResource.FreshLooseOverride = prevFreshOverride;
            Programs.State.ShaderReloadWanted = prevReloadWanted;
            Programs.State.SpliceStale = prevSpliceStale;
        }

        var snap = new WorkshopSnapshotData
        {
            EnabledBoot = true,
            PendingApply = false,
            Recursive = true,
            BootScanned = true,
            HotReloadEnabled = true,
            PriorityMode = 0,
            DevPriorityMode = 0,
            AcfFoundCount = 1,
            ScanMs = 4,
            MountedOverrideMods = 2,
            MountedOverrideFiles = 15,
            MountedDevMods = 1,
            MountedDevFiles = 6,
            TotalConflicts = 2,
            TwoDaConflicts = 1,
            WatchFileCount = 6,
            ActiveProfile = "default",
            Profiles = new[] { "default", "dev-bench" },
            Roots = new[] { "/steam/steamapps/workshop/content/704450" },
            Mods = new[]
            {
                new WorkshopModEntry
                {
                    Id = 1001,
                    SteamId = 1001,
                    Uid = "ws:1001",
                    Tier = 0,
                    Enabled = true,
                    Mounted = true,
                    Source = 0,
                    SourceKind = 0,
                    TitleSource = 2,
                    OverrideFiles = 10,
                    TotalFiles = 12,
                    SizeBytes = 2048,
                    TimeUpdated = 1700000000,
                    BucketsMask = 1,
                    ConflictWins = 1,
                    ConflictLosses = 1,
                    TwoDaConflictCount = 1,
                    UppercaseRepaired = 2,
                    NestedRepaired = 1,
                    VanillaShdCount = 1,
                    DepIssueCount = 1,
                    DisplayTitle = "Verdant Wilderness Override Pack",
                    SummaryDesc = "override, tlk",
                    Description = "Lush trees and grass overrides for NWN:EE.",
                    Tags = "override, foliage",
                    InstallPath = "/steam/steamapps/workshop/content/704450/1001",
                },
                new WorkshopModEntry
                {
                    Id = 1002,
                    SteamId = 1002,
                    Uid = "ws:1002",
                    Tier = 0,
                    Enabled = true,
                    Mounted = true,
                    Source = 0,
                    SourceKind = 0,
                    TitleSource = 2,
                    OverrideFiles = 5,
                    TotalFiles = 5,
                    SizeBytes = 512,
                    TimeUpdated = 1700000500,
                    BucketsMask = 3,
                    ConflictLosses = 1,
                    TwoDaConflictCount = 1,
                    DisplayTitle = "Portraits Plus",
                    SummaryDesc = "portraits",
                    Description = "Extra character portraits.",
                    Tags = "portraits",
                    InstallPath = "/steam/steamapps/workshop/content/704450/1002",
                },
                new WorkshopModEntry
                {
                    Id = 1004,
                    Uid = "ovr:tower_shields",
                    Tier = 0,
                    Enabled = false,
                    Source = 0,
                    SourceKind = 3,
                    TitleSource = 3,
                    OverrideFiles = 3,
                    TotalFiles = 3,
                    SizeBytes = 4096,
                    BucketsMask = 1,
                    HasManifest = true,
                    DisplayTitle = "Tower Shields Pack",
                    SummaryDesc = "override",
                    Description = "Optional tower shield models.",
                    InstallPath = "/nwn/override/tower_shields",
                },
                new WorkshopModEntry
                {
                    Id = 1003,
                    SteamId = 1003,
                    Uid = "ws:1003",
                    Tier = 0,
                    Enabled = false,
                    Source = 2,
                    SourceKind = 2,
                    TitleSource = 0,
                    DisplayTitle = "Workshop #1003",
                    SummaryDesc = "override",
                    InstallPath = "/steam/steamapps/workshop/content/704450/1003",
                },
                new WorkshopModEntry
                {
                    Id = 2001,
                    Uid = "dev:my_wip_shaders",
                    Tier = 1,
                    Enabled = true,
                    Mounted = true,
                    Source = 1,
                    SourceKind = 6,
                    TitleSource = 1,
                    OverrideFiles = 6,
                    TotalFiles = 6,
                    SizeBytes = 8192,
                    BucketsMask = 1,
                    GitBranch = "feat/lighting",
                    DisplayTitle = "My WIP Shaders",
                    SummaryDesc = "development",
                    Description = "Local shader iteration repo.",
                    InstallPath = "/nwn/development/my_wip_shaders",
                },
            },
            Conflicts = new[]
            {
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = false,
                    LocalParticipates = true,
                    NaturalWinnerIsLocal = true,
                    BucketLabel = "override",
                    Filename = "gui_panel.tga",
                    WinnerId = 0,
                    WinnerUid = "",
                    WinnerIsLocal = true,
                    ShadowedIds = new ulong[] { 1001 },
                    ShadowedUids = new[] { "ws:1001" },
                    CandidateUids = new[] { "ws:1001" },
                },
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = true,
                    BucketLabel = "override",
                    Filename = "placeables.2da",
                    WinnerId = 1001,
                    WinnerUid = "ws:1001",
                    NaturalWinnerUid = "ws:1001",
                    WinnerIsLocal = false,
                    ShadowedIds = new ulong[] { 1002 },
                    ShadowedUids = new[] { "ws:1002" },
                    CandidateUids = new[] { "ws:1001", "ws:1002" },
                },
            },
            Links = new[]
            {
                new WorkshopLinkEntry
                {
                    Tier = 1,
                    Uid = "link_dev:my_repo",
                    Slug = "my_repo",
                    Path = "/tmp/my_repo",
                },
            },
            HotEvents = new[]
            {
                new WorkshopHotEvent
                {
                    TimestampMs = 12340,
                    PackageName = "my_wip_shaders",
                    FileLabel = "test_glow.shd",
                    Action = "reload",
                },
            },
            DepIssues = new[]
            {
                new WorkshopDepIssue
                {
                    Kind = 0,
                    ModUid = "ws:1001",
                    Target = "ovr:base_pack",
                    Message = "Requires missing package 'ovr:base_pack'",
                },
            },
            Warnings = new[] { "Verdant Wilderness Override Pack (ws:1001): contains 1 vanilla .shd file(s)" },
        };

        byte toggledTier = 255;
        string toggledUid = "";
        bool toggledTo = false;
        string actUid = "";
        int actSlot = -1;
        int setAllCalls = 0;
        byte setAllTier = 255;
        bool setAllVal = false;
        string renamedUid = "";
        string renamedTo = "";
        int prioSet = -1;
        int resetCount = 0;
        byte resetTier = 255;
        int refreshCount = 0;
        int fetchCount = 0;
        int autoSortCount = 0;
        bool devMasterSet = false;
        string manifestCreatedUid = "";
        string selectedProfile = "";
        string importedCode = "";
        byte addedLinkTier = 255;
        string addedLinkPath = "";
        string removedLinkUid = "";
        bool hotReloadSet = true;
        int forceReloadCount = 0;
        byte sepAddedTier = 255;
        string sepAddedTitle = "";
        byte sepAddedColor = 255;
        string sepRemovedUid = "";
        string sepCollapsedUid = "";
        bool sepCollapsedTo = false;
        byte sepColorSet = 255;
        string[]? disabledBatch = null;
        int testToastCount = 0;
        var copied = new List<string>();

        WorkshopWindow win = null!;
        win = new WorkshopWindow
        {
            SnapshotProvider = () => snap,
            ReportProvider = () => "Synthetic Workshop Report",
            FetchStatusProvider = () => (false, ""),
            OnToggleModUid = (tier, uid, en) => { toggledTier = tier; toggledUid = uid; toggledTo = en; },
            OnActivateModUidAt = (tier, uid, slot) => { toggledTier = tier; actUid = uid; actSlot = slot; },
            OnSetTierAllEnabled = (tier, en) => { setAllCalls++; setAllTier = tier; setAllVal = en; },
            OnSetTitleUid = (uid, t) => { renamedUid = uid; renamedTo = t; },
            OnSetPriority = p => prioSet = p,
            OnResetTierOrder = tier => { resetCount++; resetTier = tier; },
            OnAutoSortTier = _ => autoSortCount++,
            OnSetDevMasterOff = off => devMasterSet = off,
            OnCreateManifest = uid => { manifestCreatedUid = uid; return true; },
            OnSelectProfile = name => selectedProfile = name,
            OnExportProfile = () => "CXMODS1;v1",
            OnImportProfile = code => { importedCode = code; return true; },
            OnReadClipboard = () => win.View == WorkshopWindow.ManagerView.DevHotReload ? "/tmp/extra_dev" : "CXMODS1;clip",
            OnAddLink = (tier, path) => { addedLinkTier = tier; addedLinkPath = path; return true; },
            OnRemoveLink = uid => removedLinkUid = uid,
            OnSetHotReload = on => hotReloadSet = on,
            OnForceDevReload = () => forceReloadCount++,
            OnAddSeparator = (tier, title, color) => { sepAddedTier = tier; sepAddedTitle = title; sepAddedColor = color; },
            OnRemoveSeparator = (_, uid) => sepRemovedUid = uid,
            OnSetSeparatorCollapsed = (_, uid, col) => { sepCollapsedUid = uid; sepCollapsedTo = col; },
            OnSetSeparatorColor = (_, _, col) => sepColorSet = col,
            OnDisableModsBatch = (_, uids) => disabledBatch = uids,
            OnTestToast = () => testToastCount++,
            OnRefresh = () => refreshCount++,
            OnFetchMetadata = () => fetchCount++,
            OnCopyText = t => copied.Add(t),
        };

        win.OpenAt(1280, 800, 18f, body, small);
        win.MouseUp();
        check.Expect(win.Open && win.View == WorkshopWindow.ManagerView.ModManager, "opens on ModManager view");
        check.Expect(win.ActiveRows.Count == 2 && win.InactiveRows.Count == 2,
            $"splits Active=2 Inactive=2 (act={win.ActiveRows.Count}, inact={win.InactiveRows.Count})");
        check.Expect(win.SelectedUid == "ws:1001" && win.ActiveRows[1].ConflictTag == "Shadowed",
            "auto-selects #1 active mod and tags conflicting active partner");

        // Source filter chips & Search filter + clear
        win.SourceFilterRect(2, out float sfx0, out float sfx1, out float sfy0, out float sfy1); // OVR
        win.MouseDown((sfx0 + sfx1) * 0.5f, (sfy0 + sfy1) * 0.5f); win.MouseUp();
        check.Expect(win.ActiveRows.Count == 0 && win.InactiveRows.Count == 1 && win.InactiveRows[0].Uid == "ovr:tower_shields",
            "OVR source chip filters down to override/ folder mods");
        win.SourceFilterRect(0, out float sf0x0, out float sf0x1, out float sf0y0, out float sf0y1); // All
        win.MouseDown((sf0x0 + sf0x1) * 0.5f, (sf0y0 + sf0y1) * 0.5f); win.MouseUp();

        win.SearchBoxRect(out float sbx0, out float sbx1, out float sby0, out float sby1);
        win.MouseDown((sbx0 + sbx1) * 0.5f, (sby0 + sby1) * 0.5f); win.MouseUp();
        win.TextInput("Tower");
        check.Expect(win.ActiveRows.Count == 0 && win.InactiveRows.Count == 1 && win.InactiveRows[0].Uid == "ovr:tower_shields",
            "search filters both lists live");
        win.SearchClearRect(out float clx0, out float clx1, out float cly0, out float cly1);
        win.MouseDown((clx0 + clx1) * 0.5f, (cly0 + cly1) * 0.5f); win.MouseUp();
        check.Expect(win.SearchText == "" && win.ActiveRows.Count == 2, "search clear restores lists");

        // Double-click Inactive ovr:tower_shields activates it
        float rowCenterYInact = win.InactiveCol.Y + 0.6f * win.Em;
        win.MouseDown(win.InactiveCol.X + 20f, rowCenterYInact, clicks: 2);
        win.MouseUp();
        check.Expect(toggledTier == 0 && toggledUid == "ovr:tower_shields" && toggledTo, "double-click Inactive row toggles mod on");

        // Drag reorder inside Active (ws:1001 from slot 0 down below ws:1002 -> target index 1)
        float row0ActY = win.ActiveCol.Y + 1.0f * win.Em;
        float row1BotY = win.ActiveCol.Y + 2f * 2.95f * win.Em + 2f;
        win.MouseDown(win.ActiveCol.X + 40f, row0ActY);
        win.MouseMove(win.ActiveCol.X + 40f, row1BotY);
        check.Expect(win.Dragging, "dragging Active row enters Dragging state");
        win.MouseUp();
        check.Expect(!win.Dragging && actUid == "ws:1001" && actSlot == 1,
            $"intra-column drag reorders ws:1001 to post-removal slot 1 (got uid={actUid}, slot={actSlot})");

        // Cross-column drag Inactive ovr:tower_shields onto top of Active (slot 0)
        actUid = ""; actSlot = -1;
        win.MouseDown(win.InactiveCol.X + 20f, rowCenterYInact);
        win.MouseMove(win.ActiveCol.X + 40f, win.ActiveCol.Y + 4f);
        win.MouseUp();
        check.Expect(actUid == "ovr:tower_shields" && actSlot == 0,
            $"cross-column Inactive->Active drops at slot 0 (got uid={actUid}, slot={actSlot})");

        // Cross-column drag Active ws:1002 onto Inactive deactivates it
        toggledUid = ""; toggledTo = true;
        float row1ActY = win.ActiveCol.Y + 2.95f * win.Em + 1.0f * win.Em;
        win.MouseDown(win.ActiveCol.X + 40f, row1ActY);
        win.MouseMove(win.InactiveCol.X + 20f, rowCenterYInact);
        win.MouseUp();
        check.Expect(toggledUid == "ws:1002" && !toggledTo, "cross-column Active->Inactive deactivates mod");

        // Keyboard navigation & Alt+Down reorder
        actUid = ""; actSlot = -1;
        win.MouseDown(win.ActiveCol.X + 40f, row0ActY); win.MouseUp();
        win.KeyDown(0x40000051, 0x0100); // not-an-offset: SDLK_DOWN + KMOD_LALT
        check.Expect(actUid == "ws:1001" && actSlot == 1, "Alt+Down moves selected Active mod down 1");

        // Inline Rename in Inspector
        win.InspButtonRect(5, out float rnx0, out float rnx1, out float rny0, out float rny1);
        win.MouseDown((rnx0 + rnx1) * 0.5f, (rny0 + rny1) * 0.5f); win.MouseUp();
        check.Expect(win.Renaming, "Rename button enters rename edit mode");
        for (int i = 0; i < 64; i++) win.KeyDown(0x08, 0); // not-an-offset: Backspace clears seeded title
        win.TextInput("My Custom Trees");
        win.KeyDown(0x0D, 0); // not-an-offset: Return commits rename
        check.Expect(!win.Renaming && renamedUid == "ws:1001" && renamedTo == "My Custom Trees",
            "Enter commits custom rename via OnSetTitleUid");

        // Copy URL + Copy Path + Overlap Jump + Priority + Enable All + SubToolbar actions
        win.InspButtonRect(6, out float ux0, out float ux1, out float uy0, out float uy1);
        win.MouseDown((ux0 + ux1) * 0.5f, (uy0 + uy1) * 0.5f); win.MouseUp();
        win.InspButtonRect(7, out float px0, out float px1, out float py0, out float py1);
        win.MouseDown((px0 + px1) * 0.5f, (py0 + py1) * 0.5f); win.MouseUp();

        win.InspectorCol.Offset = win.InspectorCol.MaxOffset;
        win.MouseDown(win.InspectorCol.X + 20f, win.InspectorOverlapRowScreenY(1)); win.MouseUp();
        check.Expect(win.SelectedUid == "ws:1002", $"Inspector overlap row click jumps selection to ws:1002 (got {win.SelectedUid})");

        win.PrioritySegmentRect(1, out float prx0, out float prx1, out float pry0, out float pry1);
        win.MouseDown((prx0 + prx1) * 0.5f, (pry0 + pry1) * 0.5f); win.MouseUp();
        win.PaneToggleAllRect(false, out float eax0, out float eax1, out float eay0, out float eay1);
        win.MouseDown((eax0 + eax1) * 0.5f, (eay0 + eay1) * 0.5f); win.MouseUp();

        win.AutoSortBtnRect(out float asx0, out float asx1, out float asy0, out float asy1);
        win.MouseDown((asx0 + asx1) * 0.5f, (asy0 + asy1) * 0.5f); win.MouseUp();
        win.DevMasterBtnRect(out float dmx0, out float dmx1, out float dmy0, out float dmy1);
        win.MouseDown((dmx0 + dmx1) * 0.5f, (dmy0 + dmy1) * 0.5f); win.MouseUp();
        win.ProfileBtnRect(3, out float exx0, out float exx1, out float exy0, out float exy1); // Export
        win.MouseDown((exx0 + exx1) * 0.5f, (exy0 + exy1) * 0.5f); win.MouseUp();
        win.ProfileBtnRect(4, out float imx0, out float imx1, out float imy0, out float imy1); // Import
        win.MouseDown((imx0 + imx1) * 0.5f, (imy0 + imy1) * 0.5f); win.MouseUp();

        check.Expect(copied.Count == 3 && prioSet == 1 && setAllCalls == 1 && setAllTier == 0 && setAllVal
            && autoSortCount == 1 && devMasterSet && importedCode == "CXMODS1;clip",
            "Inspector URL/Path, Priority, Enable All, Auto-Sort, Dev Master, and Profile Export/Import work");

        // Switch to Dev tier & Create cx-mod.toml
        win.TierSegmentRect(1, out float dt0, out float dt1, out float dty0, out float dty1);
        win.MouseDown((dt0 + dt1) * 0.5f, (dty0 + dty1) * 0.5f); win.MouseUp();
        check.Expect(win.ActiveTier == 1 && win.SelectedUid == "dev:my_wip_shaders",
            $"switching to Dev tier selects dev:my_wip_shaders (got {win.SelectedUid})");
        win.InspButtonRect(6, out float cmx0, out float cmx1, out float cmy0, out float cmy1);
        win.MouseDown((cmx0 + cmx1) * 0.5f, (cmy0 + cmy1) * 0.5f); win.MouseUp();
        check.Expect(manifestCreatedUid == "dev:my_wip_shaders", "Create cx-mod.toml triggers OnCreateManifest");
        win.TierSegmentRect(0, out float ot0, out float ot1, out float oty0, out float oty1);
        win.MouseDown((ot0 + ot1) * 0.5f, (oty0 + oty1) * 0.5f); win.MouseUp();

        // Footer buttons: Fetch, two-click Reset, Copy Report, Apply & Refresh
        win.FooterButtonRect(0, out float f0x0, out float f0x1, out float f0y0, out float f0y1);
        win.MouseDown((f0x0 + f0x1) * 0.5f, (f0y0 + f0y1) * 0.5f); win.MouseUp();
        win.FooterButtonRect(1, out float f1x0, out float f1x1, out float f1y0, out float f1y1);
        win.MouseDown((f1x0 + f1x1) * 0.5f, (f1y0 + f1y1) * 0.5f); win.MouseUp();
        check.Expect(resetCount == 0, "first Reset click arms confirmation");
        win.MouseDown((f1x0 + f1x1) * 0.5f, (f1y0 + f1y1) * 0.5f); win.MouseUp();
        win.FooterButtonRect(2, out float f2x0, out float f2x1, out float f2y0, out float f2y1);
        win.MouseDown((f2x0 + f2x1) * 0.5f, (f2y0 + f2y1) * 0.5f); win.MouseUp();
        win.FooterButtonRect(3, out float f3x0, out float f3x1, out float f3y0, out float f3y1);
        win.MouseDown((f3x0 + f3x1) * 0.5f, (f3y0 + f3y1) * 0.5f); win.MouseUp();
        check.Expect(fetchCount == 1 && resetCount == 1 && resetTier == 0 && refreshCount == 1 && copied.Count == 4,
            "Footer Fetch, two-click Reset, Copy Report, and Apply & Refresh work");

        // Tab 1: All Overlaps + 2DA Only filter
        win.ViewTabRect(1, out float vt1x0, out float vt1x1, out float vt1y0, out float vt1y1);
        win.MouseDown((vt1x0 + vt1x1) * 0.5f, (vt1y0 + vt1y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.AllOverlaps && win.OverlapRows.Count == 2,
            "All Overlaps tab lists filtered conflicts");
        win.OverlapFilterRect(3, out float ofx0, out float ofx1, out float ofy0, out float ofy1);
        win.MouseDown((ofx0 + ofx1) * 0.5f, (ofy0 + ofy1) * 0.5f); win.MouseUp();
        check.Expect(win.OverlapFilter == 3 && win.OverlapRows.Count == 1 && win.OverlapRows[0].Is2da,
            "2DA Only filter narrows overlaps to 2DA conflict");
        win.OverlapFilterRect(0, out float of0x0, out float of0x1, out float of0y0, out float of0y1);
        win.MouseDown((of0x0 + of0x1) * 0.5f, (of0y0 + of0y1) * 0.5f); win.MouseUp();

        // Tab 2: Dev & Hot-Reload actions + Link add/remove
        win.ViewTabRect(2, out float vt2x0, out float vt2x1, out float vt2y0, out float vt2y1);
        win.MouseDown((vt2x0 + vt2x1) * 0.5f, (vt2y0 + vt2y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.DevHotReload && win.DevLinkRows.Count == 1 && win.DevEventRows.Count == 1,
            "Dev & Hot-Reload tab displays linked folders and live event feed");
        win.DevControlBtnRect(0, out float dc0x0, out float dc0x1, out float dc0y0, out float dc0y1);
        win.MouseDown((dc0x0 + dc0x1) * 0.5f, (dc0y0 + dc0y1) * 0.5f); win.MouseUp();
        win.DevControlBtnRect(3, out float dc3x0, out float dc3x1, out float dc3y0, out float dc3y1);
        win.MouseDown((dc3x0 + dc3x1) * 0.5f, (dc3y0 + dc3y1) * 0.5f); win.MouseUp();
        win.DevControlBtnRect(4, out float dc4x0, out float dc4x1, out float dc4y0, out float dc4y1); // Paste
        win.MouseDown((dc4x0 + dc4x1) * 0.5f, (dc4y0 + dc4y1) * 0.5f); win.MouseUp();
        win.DevControlBtnRect(6, out float dc6x0, out float dc6x1, out float dc6y0, out float dc6y1); // Add Link
        win.MouseDown((dc6x0 + dc6x1) * 0.5f, (dc6y0 + dc6y1) * 0.5f); win.MouseUp();
        win.DevLinkRowRemoveRect(0, out float dlrx0, out float dlrx1, out float dlry0, out float dlry1);
        win.MouseDown((dlrx0 + dlrx1) * 0.5f, (dlry0 + dlry1) * 0.5f); win.MouseUp();
        check.Expect(!hotReloadSet && forceReloadCount == 1 && addedLinkTier == 1 && addedLinkPath == "/tmp/extra_dev"
            && removedLinkUid == "link_dev:my_repo",
            "Dev tab Watchdog, Reload Now, Paste+Add Link, and Remove Link buttons invoke callbacks");

        // Tab 3: Status & Paths
        win.ViewTabRect(3, out float vt3x0, out float vt3x1, out float vt3y0, out float vt3y1);
        win.MouseDown((vt3x0 + vt3x1) * 0.5f, (vt3y0 + vt3y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.StatusAndPaths && win.StatusRows.Count >= 4,
            "Status & Paths tab builds status/roots/warnings rows");

        // Tab 4: Dedicated Settings tab
        win.ViewTabRect(4, out float vt4x0, out float vt4x1, out float vt4y0, out float vt4y1);
        win.MouseDown((vt4x0 + vt4x1) * 0.5f, (vt4y0 + vt4y1) * 0.5f); win.MouseUp();
        check.Expect(win.View == WorkshopWindow.ManagerView.Settings, "switches to Settings tab");
        win.SettingsTestToastRect(out float ttx0, out float ttx1, out float tty0, out float tty1);
        win.MouseDown((ttx0 + ttx1) * 0.5f, (tty0 + tty1) * 0.5f); win.MouseUp();
        check.Expect(testToastCount == 1, "Settings Test Toast button triggers OnTestToast");

        // Separators in ModManager view: + Sep creation, collapse hiding, search revealing, rank skipping, and Inspector controls
        win.ViewTabRect(0, out float vt0x0, out float vt0x1, out float vt0y0, out float vt0y1);
        win.MouseDown((vt0x0 + vt0x1) * 0.5f, (vt0y0 + vt0y1) * 0.5f); win.MouseUp();
        win.PaneAddSepRect(out float spx0, out float spx1, out float spy0, out float spy1);
        win.MouseDown((spx0 + spx1) * 0.5f, (spy0 + spy1) * 0.5f); win.MouseUp();
        check.Expect(win.CreatingSeparator, "+ Sep enters inline separator creation bar");
        win.TextInput("Textures");
        win.SepCreateColorRect(2, out float sc2x0, out float sc2x1, out float sc2y0, out float sc2y1);
        win.MouseDown((sc2x0 + sc2x1) * 0.5f, (sc2y0 + sc2y1) * 0.5f); win.MouseUp();
        win.KeyDown(0x0D, 0); // not-an-offset: Return commits new separator
        check.Expect(!win.CreatingSeparator && sepAddedTier == 0 && sepAddedTitle == "Textures" && sepAddedColor == 2,
            "inline separator bar creates separator with selected title & color");

        var sepEntry = new WorkshopModEntry
        {
            Uid = "sep:textures",
            Tier = 0,
            Enabled = true,
            Mounted = true,
            SourceKind = 10,
            IsSeparator = true,
            SepCollapsed = true,
            SepColor = 2,
            DisplayTitle = "Textures",
        };
        var withSepMods = new List<WorkshopModEntry> { sepEntry };
        withSepMods.AddRange(snap.Mods);
        snap = new WorkshopSnapshotData
        {
            EnabledBoot = snap.EnabledBoot,
            PendingApply = snap.PendingApply,
            Recursive = snap.Recursive,
            BootScanned = snap.BootScanned,
            HotReloadEnabled = snap.HotReloadEnabled,
            PriorityMode = snap.PriorityMode,
            DevPriorityMode = snap.DevPriorityMode,
            AcfFoundCount = snap.AcfFoundCount,
            ScanMs = snap.ScanMs,
            MountedOverrideMods = snap.MountedOverrideMods,
            MountedOverrideFiles = snap.MountedOverrideFiles,
            MountedDevMods = snap.MountedDevMods,
            MountedDevFiles = snap.MountedDevFiles,
            TotalConflicts = snap.TotalConflicts,
            TwoDaConflicts = snap.TwoDaConflicts,
            WatchFileCount = snap.WatchFileCount,
            ActiveProfile = snap.ActiveProfile,
            Profiles = snap.Profiles,
            Roots = snap.Roots,
            Mods = withSepMods.ToArray(),
            Conflicts = snap.Conflicts,
            Links = snap.Links,
            HotEvents = snap.HotEvents,
            DepIssues = snap.DepIssues,
            Warnings = snap.Warnings,
        };
        win.Relayout();
        check.Expect(win.ActiveRows.Count == 1 && win.ActiveRows[0].IsSeparator && win.ActiveRows[0].SectionModCount == 2,
            $"collapsed separator hides section mods cleanly (rows={win.ActiveRows.Count})");

        // Dragging Inactive item onto bottom of collapsed separator resolves past its 2 hidden mods (slot 3)
        actUid = ""; actSlot = -1;
        float rowIn0Y = win.InactiveCol.Y + 0.6f * win.Em;
        win.MouseDown(win.InactiveCol.X + 20f, rowIn0Y);
        win.MouseMove(win.ActiveCol.X + 40f, win.ActiveCol.Y + 5f * win.Em);
        win.MouseUp();
        check.Expect(actUid == "ovr:tower_shields" && actSlot == 3,
            $"drag onto below collapsed separator lands after hidden mods (slot={actSlot})");

        // Dragging separator onto Inactive is a safe no-op
        toggledUid = "";
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.8f * win.Em);
        win.MouseMove(win.InactiveCol.X + 20f, rowIn0Y);
        win.MouseUp();
        check.Expect(toggledUid == "", "dragging separator onto Inactive does not disable anything");

        // Search still reveals mods inside a collapsed separator
        win.MouseDown((sbx0 + sbx1) * 0.5f, (sby0 + sby1) * 0.5f); win.MouseUp();
        win.TextInput("Verdant");
        check.Expect(win.ActiveRows.Count == 1 && win.ActiveRows[0].Uid == "ws:1001" && win.ActiveRows[0].ActiveRank == 0,
            "search reveals matching mod inside collapsed separator");
        win.MouseDown((clx0 + clx1) * 0.5f, (cly0 + cly1) * 0.5f); win.MouseUp();

        // Double-click collapsed separator asks to expand; expanded view numbers #1, #2 skipping separator
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.8f * win.Em, clicks: 2); win.MouseUp();
        check.Expect(sepCollapsedUid == "sep:textures" && !sepCollapsedTo, "double-click separator toggles collapsed");

        withSepMods[0] = new WorkshopModEntry
        {
            Uid = "sep:textures",
            Tier = 0,
            Enabled = true,
            Mounted = true,
            SourceKind = 10,
            IsSeparator = true,
            SepCollapsed = false,
            SepColor = 2,
            DisplayTitle = "Textures",
        };
        snap = new WorkshopSnapshotData
        {
            EnabledBoot = snap.EnabledBoot,
            Recursive = snap.Recursive,
            BootScanned = snap.BootScanned,
            HotReloadEnabled = snap.HotReloadEnabled,
            ActiveProfile = snap.ActiveProfile,
            Profiles = snap.Profiles,
            Roots = snap.Roots,
            Mods = withSepMods.ToArray(),
            Conflicts = snap.Conflicts,
            Links = snap.Links,
            HotEvents = snap.HotEvents,
            DepIssues = snap.DepIssues,
            Warnings = snap.Warnings,
        };
        win.Relayout();
        check.Expect(win.ActiveRows.Count == 3 && win.ActiveRows[1].RankLabel == "#1" && win.ActiveRows[2].RankLabel == "#2",
            "expanded separator preserves #1/#2 ranks on real mods only");

        // Inspector controls for selected separator: swatch color, Disable Mods batch, Delete Sep
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.8f * win.Em); win.MouseUp();
        win.InspSepSwatchRect(4, out float swx0, out float swx1, out float swy0, out float swy1);
        win.MouseDown((swx0 + swx1) * 0.5f, (swy0 + swy1) * 0.5f); win.MouseUp();
        win.InspButtonRect(6, out float dmx2x0, out float dmx2x1, out float dmx2y0, out float dmx2y1);
        win.MouseDown((dmx2x0 + dmx2x1) * 0.5f, (dmx2y0 + dmx2y1) * 0.5f); win.MouseUp();
        win.InspButtonRect(7, out float delx0, out float delx1, out float dely0, out float dely1);
        win.MouseDown((delx0 + delx1) * 0.5f, (dely0 + dely1) * 0.5f); win.MouseUp();
        check.Expect(sepColorSet == 4 && disabledBatch is { Length: 2 } && sepRemovedUid == "sep:textures",
            "separator Inspector color swatch, Disable Section batch, and Delete Sep work");

        // Zero-allocation steady-state Emit proof across ALL 5 views (including separators & Settings).
        var vb = new VertexBatch(body.SolidU, body.SolidV);
        WorkshopWindow.ManagerView[] views =
        {
            WorkshopWindow.ManagerView.ModManager,
            WorkshopWindow.ManagerView.AllOverlaps,
            WorkshopWindow.ManagerView.DevHotReload,
            WorkshopWindow.ManagerView.StatusAndPaths,
            WorkshopWindow.ManagerView.Settings,
        };
        foreach (WorkshopWindow.ManagerView view in views)
        {
            win.SetView(view);
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
            check.Expect(vb.VertexCount > 0, $"Emit on {view} produces vertices");
            long beforeAlloc = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 100; i++)
            {
                vb.Reset(body.SolidU, body.SolidV);
                win.Emit(vb);
            }
            long allocDelta = GC.GetAllocatedBytesForCurrentThread() - beforeAlloc;
            check.Expect(allocDelta == 0, $"100 consecutive Emit frames on {view} allocate nothing ({allocDelta} bytes)");
        }

        // Ctrl+F does not arm search on Settings, and works on ModManager.
        win.SetView(WorkshopWindow.ManagerView.Settings);
        win.KeyDown(0x66, 0x0040);
        check.Expect(!win.SearchFocused, "Ctrl+F does not focus search on Settings tab");
        win.SetView(WorkshopWindow.ManagerView.ModManager);
        win.KeyDown(0x66, 0x0040);
        check.Expect(win.SearchFocused, "Ctrl+F focuses search on ModManager tab");
        win.TextInput("Verdant");
        check.Expect(win.ActiveRows.Count == 1 && win.ActiveRows[0].Uid == "ws:1001", "Search text input filters rows");
        win.KeyDown(0x1B, 0); // clear search focus

        // Profile dropdown: opens menu, hovers & picks profile, 0-alloc Emit while open, Escape & outside click dismiss dropdown before modal.
        win.ProfileBtnRect(0, out float pbx0, out float pbx1, out float pby0, out float pby1);
        win.MouseDown((pbx0 + pbx1) * 0.5f, (pby0 + pby1) * 0.5f); win.MouseUp();
        check.Expect(win.ProfileDrop.Open && win.Contains(win.ProfileDrop.X + 5f, win.ProfileDrop.Y + 5f),
            "clicking profile box opens ProfileDrop within modal hit-test");
        float dropRow1X = win.ProfileDrop.X + 10f;
        float dropRow1Y = win.ProfileDrop.ItemTop(1) + win.ProfileDrop.ItemH * 0.5f;
        win.MouseMove(dropRow1X, dropRow1Y);
        check.Expect(win.ProfileDrop.Hover == 1, "hovering row 1 highlights dev-bench in ProfileDrop");
        win.MouseDown(dropRow1X, dropRow1Y); win.MouseUp();
        check.Expect(!win.ProfileDrop.Open && selectedProfile == "dev-bench",
            $"clicking row 1 selects dev-bench and closes ProfileDrop (selected={selectedProfile})");

        win.MouseDown((pbx0 + pbx1) * 0.5f, (pby0 + pby1) * 0.5f); win.MouseUp();
        check.Expect(win.ProfileDrop.Open, "clicking profile box re-opens ProfileDrop");
        vb.Reset(body.SolidU, body.SolidV);
        win.Emit(vb);
        check.Expect(vb.VertexCount > 0, "Emit with ProfileDrop open produces vertices");
        long dropBeforeAlloc = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long dropAllocDelta = GC.GetAllocatedBytesForCurrentThread() - dropBeforeAlloc;
        check.Expect(dropAllocDelta == 0, $"100 consecutive Emit frames with ProfileDrop open allocate nothing ({dropAllocDelta} bytes)");
        win.KeyDown(0x1B, 0);
        check.Expect(!win.ProfileDrop.Open && win.Open, "Escape closes ProfileDrop without closing modal");

        win.MouseDown((pbx0 + pbx1) * 0.5f, (pby0 + pby1) * 0.5f); win.MouseUp();
        check.Expect(win.ProfileDrop.Open, "ProfileDrop opens again before outside-click test");
        win.MouseDown(win.X + 5f, win.Y + win.H + 30f); win.MouseUp();
        check.Expect(!win.ProfileDrop.Open && win.Open, "first outside click closes ProfileDrop without closing modal");

        // Per-file conflict pin UX: picker dropdown, Escape/0-alloc while open, Pinned chip, Inspector [x], and 2-click Reset All Pins.
        byte pinSetTier = 255;
        string pinSetBucket = "", pinSetFile = "", pinSetTarget = "";
        byte pinClearTier = 255;
        string pinClearBucket = "", pinClearFile = "";
        bool pinClearAllCalled = false;
        win.OnSetFilePin = (tier, bucket, file, target) =>
        {
            pinSetTier = tier; pinSetBucket = bucket; pinSetFile = file; pinSetTarget = target;
        };
        win.OnClearFilePin = (tier, bucket, file) =>
        {
            pinClearTier = tier; pinClearBucket = bucket; pinClearFile = file;
        };
        win.OnClearAllFilePins = () => { pinClearAllCalled = true; };

        win.SearchClearRect(out float sclX0, out float sclX1, out float sclY0, out float sclY1);
        win.MouseDown((sclX0 + sclX1) * 0.5f, (sclY0 + sclY1) * 0.5f); win.MouseUp();
        check.Expect(win.SearchText == "", "SearchClearRect clears search filter before overlap pin test");

        win.SetView(WorkshopWindow.ManagerView.AllOverlaps);
        check.Expect(win.OverlapRows.Count == 2, $"AllOverlaps shows 2 conflict rows before pin test (count={win.OverlapRows.Count})");
        win.OverlapControlsRect(1, false, out float opPickX0, out float opPickX1, out _, out _, out float opCy0, out float opCy1);
        win.MouseDown((opPickX0 + opPickX1) * 0.5f, (opCy0 + opCy1) * 0.5f); win.MouseUp();
        check.Expect(win.ConflictDrop.Open
                     && win.ConflictDrop.Choices.Length == 3
                     && win.Contains(win.ConflictDrop.X + 5f, win.ConflictDrop.Y + 5f),
            $"clicking overlap picker opens ConflictDrop with 3 choices (count={win.ConflictDrop.Choices.Length})");
        vb.Reset(body.SolidU, body.SolidV);
        win.Emit(vb);
        long cdropBeforeAlloc = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long cdropAllocDelta = GC.GetAllocatedBytesForCurrentThread() - cdropBeforeAlloc;
        check.Expect(cdropAllocDelta == 0, $"100 consecutive Emit frames with ConflictDrop open allocate nothing ({cdropAllocDelta} bytes)");
        win.KeyDown(0x1B, 0);
        check.Expect(!win.ConflictDrop.Open && win.Open, "Escape closes ConflictDrop without closing modal");

        win.MouseDown((opPickX0 + opPickX1) * 0.5f, (opCy0 + opCy1) * 0.5f); win.MouseUp();
        float cdropRow2X = win.ConflictDrop.X + 10f;
        float cdropRow2Y = win.ConflictDrop.ItemTop(2) + win.ConflictDrop.ItemH * 0.5f;
        win.MouseMove(cdropRow2X, cdropRow2Y);
        check.Expect(win.ConflictDrop.Hover == 2, "hovering row 2 highlights second candidate in ConflictDrop");
        win.MouseDown(cdropRow2X, cdropRow2Y); win.MouseUp();
        check.Expect(!win.ConflictDrop.Open
                     && pinSetTier == 0 && pinSetBucket == "override"
                     && pinSetFile == "placeables.2da" && pinSetTarget == "ws:1002",
            $"picking ConflictDrop row 2 invokes OnSetFilePin(ws:1002) (target={pinSetTarget})");

        var pinMods = new List<WorkshopModEntry>(snap.Mods.Length);
        foreach (WorkshopModEntry pm in snap.Mods)
        {
            if (pm.IsSeparator) continue;
            uint pWins = pm.Uid == "ws:1002" ? 1u : pm.PinWins;
            uint pLoss = pm.Uid == "ws:1001" ? 1u : pm.PinLosses;
            pinMods.Add(new WorkshopModEntry
            {
                Id = pm.Id,
                SteamId = pm.SteamId,
                Uid = pm.Uid,
                Tier = pm.Tier,
                Enabled = pm.Enabled,
                Mounted = pm.Mounted,
                Source = pm.Source,
                SourceKind = pm.SourceKind,
                TitleSource = pm.TitleSource,
                HasManifest = pm.HasManifest,
                IsArchive = pm.IsArchive,
                OverrideFiles = pm.OverrideFiles,
                TotalFiles = pm.TotalFiles,
                SizeBytes = pm.SizeBytes,
                ConflictWins = pm.ConflictWins,
                ConflictLosses = pm.ConflictLosses,
                PinWins = pWins,
                PinLosses = pLoss,
                TwoDaConflictCount = pm.TwoDaConflictCount,
                TimeUpdated = pm.TimeUpdated,
                BucketsMask = pm.BucketsMask,
                DisplayTitle = pm.DisplayTitle,
                SummaryDesc = pm.SummaryDesc,
                Description = pm.Description,
                Tags = pm.Tags,
                InstallPath = pm.InstallPath,
            });
        }
        snap = new WorkshopSnapshotData
        {
            EnabledBoot = snap.EnabledBoot,
            PendingApply = true,
            Recursive = snap.Recursive,
            BootScanned = snap.BootScanned,
            HotReloadEnabled = snap.HotReloadEnabled,
            TotalConflicts = 2,
            TwoDaConflicts = 1,
            ActivePinCount = 2,
            StalePinCount = 1,
            ActiveProfile = snap.ActiveProfile,
            Profiles = snap.Profiles,
            Roots = snap.Roots,
            Mods = pinMods.ToArray(),
            Conflicts = new[]
            {
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = true,
                    IsPinned = true,
                    BucketLabel = "override",
                    Filename = "placeables.2da",
                    WinnerId = 1002,
                    WinnerUid = "ws:1002",
                    NaturalWinnerUid = "ws:1001",
                    PinnedTarget = "ws:1002",
                    ShadowedIds = new ulong[] { 1001 },
                    ShadowedUids = new[] { "ws:1001" },
                    CandidateUids = new[] { "ws:1001", "ws:1002" },
                },
                new WorkshopConflictEntry
                {
                    Tier = 0,
                    Is2da = false,
                    LocalParticipates = true,
                    NaturalWinnerIsLocal = true,
                    BucketLabel = "override",
                    Filename = "gui_panel.tga",
                    WinnerId = 0,
                    WinnerUid = "",
                    WinnerIsLocal = true,
                    ShadowedIds = new ulong[] { 1001 },
                    ShadowedUids = new[] { "ws:1001" },
                    CandidateUids = new[] { "ws:1001" },
                },
            },
            UnmatchedPins = new[]
            {
                new WorkshopUnmatchedPinEntry
                {
                    Tier = 0,
                    TargetActive = false,
                    BucketLabel = "override",
                    Filename = "old_pin.tga",
                    PinnedTarget = "ws:1003",
                },
            },
            Links = snap.Links,
            HotEvents = snap.HotEvents,
            DepIssues = snap.DepIssues,
            Warnings = snap.Warnings,
        };
        win.Relayout();
        win.SetView(WorkshopWindow.ManagerView.ModManager);
        win.MouseDown(win.ActiveCol.X + 40f, win.ActiveCol.Y + 0.6f * win.Em); win.MouseUp();
        string badge0 = win.ActiveRows.Count > 0 ? win.ActiveRows[0].PinBadge : "";
        string badge1 = win.ActiveRows.Count > 1 ? win.ActiveRows[1].PinBadge : "";
        check.Expect(win.SelectedUid == "ws:1001" && win.ActiveRows.Count >= 2 && badge0 == "PIN:-1" && badge1 == "PIN:+1",
            $"ModManager rows show pin badges PIN:-1 and PIN:+1 ({badge0}, {badge1})");
        long modPinBeforeAlloc = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long modPinAllocDelta = GC.GetAllocatedBytesForCurrentThread() - modPinBeforeAlloc;
        check.Expect(modPinAllocDelta == 0, $"100 Emit frames on ModManager with pin badges/pickers allocate nothing ({modPinAllocDelta} bytes)");

        win.InspOverlapControlsRect(0, true, out _, out _, out float inspRx0, out float inspRx1, out float inspRy0, out float inspRy1);
        if (inspRy1 > win.InspectorCol.Y + win.InspectorCol.H)
            win.InspectorCol.ScrollBy(inspRy1 - (win.InspectorCol.Y + win.InspectorCol.H) + win.Em);
        win.InspOverlapControlsRect(0, true, out _, out _, out inspRx0, out inspRx1, out inspRy0, out inspRy1);
        win.MouseDown((inspRx0 + inspRx1) * 0.5f, (inspRy0 + inspRy1) * 0.5f); win.MouseUp();
        check.Expect(pinClearTier == 0 && pinClearBucket == "override" && pinClearFile == "placeables.2da",
            $"Inspector overlap [x] button invokes OnClearFilePin (file={pinClearFile})");

        win.SetView(WorkshopWindow.ManagerView.AllOverlaps);
        long ovPinBeforeAlloc = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
        }
        long ovPinAllocDelta = GC.GetAllocatedBytesForCurrentThread() - ovPinBeforeAlloc;
        check.Expect(ovPinAllocDelta == 0, $"100 Emit frames on AllOverlaps with Pinned banner/rows allocate nothing ({ovPinAllocDelta} bytes)");

        win.OverlapFilterRect(4, out float pfX0, out float pfX1, out float pfY0, out float pfY1);
        win.MouseDown((pfX0 + pfX1) * 0.5f, (pfY0 + pfY1) * 0.5f); win.MouseUp();
        check.Expect(win.OverlapFilter == 4
                     && win.OverlapRows.Count == 2
                     && win.OverlapRows[0].StatusPill == "PINNED"
                     && win.OverlapRows[1].StatusPill == "STALE PIN",
            $"Pinned chip filters to active + stale/idle pins (count={win.OverlapRows.Count})");

        pinClearFile = "";
        win.OverlapControlsRect(0, true, out _, out _, out float ovR0x0, out float ovR0x1, out float ovR0y0, out float ovR0y1);
        win.MouseDown((ovR0x0 + ovR0x1) * 0.5f, (ovR0y0 + ovR0y1) * 0.5f); win.MouseUp();
        check.Expect(pinClearFile == "placeables.2da", $"AllOverlaps row Reset button invokes OnClearFilePin (file={pinClearFile})");

        win.PinBannerResetBtnRect(out float brx0, out float brx1, out float bry0, out float bry1);
        win.MouseDown((brx0 + brx1) * 0.5f, (bry0 + bry1) * 0.5f); win.MouseUp();
        check.Expect(!pinClearAllCalled, "first click on Reset All Pins arms confirmation without clearing");
        win.MouseDown((brx0 + brx1) * 0.5f, (bry0 + bry1) * 0.5f); win.MouseUp();
        check.Expect(pinClearAllCalled, "second click on Confirm Clear invokes OnClearAllFilePins");

        // Click outside modal closes it.
        check.Expect(win.MouseDown(win.X + 5f, win.Y + win.H + 30f) && !win.Open, "click-off closes modal");
        win.MouseUp();

        // Regression checks for Metadata default, 0-updated HTTP 200, narrow/3x HudToast, hovered MenuModsIcon 0-alloc,
        // Settings padded-path 0-alloc & disabled row rejection, +Sep header gap swallow, Inspector negative-rel guard, and runes.
        check.Expect(!WorkshopKnobs.Metadata.Default, "workshop.metadata defaults to false");

        WorkshopSteamApi.FetchBatches(
            new ulong[] { 1001 },
            static _ => "{}"u8.ToArray(),
            static _ => 0,
            log,
            out string zeroMsg);
        WorkshopSteamApi.FetchBatches(
            new ulong[] { 1001 },
            static _ => null,
            static _ => 0,
            log,
            out string failMsg);
        check.Expect(zeroMsg == "No Workshop metadata returned by Steam",
            $"0-updated HTTP 200 is not reported as network failure ({zeroMsg})");
        check.Expect(failMsg == "Steam Web API request failed or offline",
            $"null HTTP response reports offline/failure ({failMsg})");

        Func<long> savedToastClock = HudToast.Clock;
        long narrowToastTick = System.Diagnostics.Stopwatch.GetTimestamp();
        try
        {
            HudToast.Clock = () => narrowToastTick;
            HudToast.Clear();
            HudToast.Push("Narrow Toast", "Testing narrow 640x720 at 3x scale", ToastKind.Info);
            narrowToastTick += System.Diagnostics.Stopwatch.Frequency / 2;
            vb.Reset(body.SolidU, body.SolidV);
            HudToast.Emit(vb, body, small, 640f, 720f, 3f);
            check.Expect(vb.VertexCount > 0, "HudToast.Emit succeeds without throwing at 640x720 3x");
        }
        finally
        {
            HudToast.Clock = savedToastClock;
            HudToast.Clear();
        }

        var hoveredIcon = new MenuModsIcon { Hovered = true };
        var iconGlyph = new Glyph { W = 24, H = 24, U0 = 0f, V0 = 0f, U1 = 1f, V1 = 1f };
        hoveredIcon.PlaceBeside(100f, 40f, 24f, 24f, 1f, iconGlyph);
        var hoveredTip = new Tooltip();
        for (int i = 0; i < 3; i++)
        {
            hoveredIcon.Tick(0.05f);
            vb.Reset(body.SolidU, body.SolidV);
            hoveredIcon.Emit(vb, iconGlyph, iconGlyph, small, 1280f, 800f, true, "Mod Manager", hoveredTip);
        }
        long iconBeforeAlloc = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            vb.Reset(body.SolidU, body.SolidV);
            hoveredIcon.Emit(vb, iconGlyph, iconGlyph, small, 1280f, 800f, true, "Mod Manager", hoveredTip);
        }
        long iconAllocDelta = GC.GetAllocatedBytesForCurrentThread() - iconBeforeAlloc;
        check.Expect(iconAllocDelta == 0, $"100 hovered MenuModsIcon.Emit frames allocate nothing ({iconAllocDelta} bytes)");

        bool origWsEnabled = WorkshopKnobs.UiEnabled();
        bool origWsRec = WorkshopKnobs.Recursive.V;
        try
        {
            win.OpenAt(1280, 800, 18f, body, small);
            win.MouseUp();
            check.Expect(win.Open && !win.Dragging, "OpenAt opens cleanly");
            win.SetView(WorkshopWindow.ManagerView.Settings);
            win.FullCol.Offset = win.FullCol.MaxOffset;
            win.SettingsPathInputRect(out float spix0, out float spix1, out float spiy0, out float spiy1);
            check.Expect(spiy0 >= win.FullCol.Y && spiy1 <= win.FullCol.Y + win.FullCol.H,
                "Settings PathEditor input is inside FullCol after scrolling to bottom");
            win.MouseDown((spix0 + spix1) * 0.5f, (spiy0 + spiy1) * 0.5f); win.MouseUp();
            check.Expect(win.Open && win.TextEditing, "clicking Settings PathEditor focuses text input without closing");
            win.TextInput("  /tmp/steam  ");
            vb.Reset(body.SolidU, body.SolidV);
            win.Emit(vb);
            check.Expect(vb.VertexCount > 0, "Settings tab Emit produces vertices");
            long padBeforeAlloc = GC.GetAllocatedBytesForCurrentThread();
            for (int i = 0; i < 100; i++)
            {
                vb.Reset(body.SolidU, body.SolidV);
                win.Emit(vb);
            }
            long padAllocDelta = GC.GetAllocatedBytesForCurrentThread() - padBeforeAlloc;
            check.Expect(padAllocDelta == 0, $"Settings tab with padded path allocates nothing ({padAllocDelta} bytes)");

            WorkshopKnobs.Recursive.Set(true);
            WorkshopKnobs.Enabled.Set(false);
            win.Relayout();
            win.FullCol.Offset = 0f;
            win.SettingsRowToggleRect(2, out float r2x0, out float r2x1, out float r2y0, out float r2y1);
            check.Expect(win.Open && r2y0 >= win.FullCol.Y && r2y1 <= win.FullCol.Y + win.FullCol.H,
                "Settings row 2 toggle is inside FullCol when scrolled to top");
            win.MouseDown((r2x0 + r2x1) * 0.5f, (r2y0 + r2y1) * 0.5f); win.MouseUp();
            check.Expect(win.Open && WorkshopKnobs.Recursive.V, "clicking gated setting row while manager off is rejected");
        }
        finally
        {
            WorkshopKnobs.Recursive.Set(origWsRec);
            WorkshopKnobs.Enabled.Set(origWsEnabled);
        }

        win.SetView(WorkshopWindow.ManagerView.ModManager);
        win.Relayout();
        int prevSetAllCalls = setAllCalls;
        win.PaneAddSepRect(out float asx2, out float asx3, out float asy2, out float asy3);
        win.MouseDown((asx2 + asx3) * 0.5f, (asy2 + asy3) * 0.5f); win.MouseUp();
        check.Expect(win.CreatingSeparator, "+ Sep enters separator creation before gap-click check");
        win.SepCreateInputRect(out _, out float scix1, out float sciy0, out float sciy1);
        win.MouseDown(scix1 + 2f, (sciy0 + sciy1) * 0.5f); win.MouseUp();
        check.Expect(!win.CreatingSeparator && setAllCalls == prevSetAllCalls,
            "clicking gap in Active pane header dismisses + Sep without re-opening or Disable All");

        win.InspectorCol.Offset = win.InspectorCol.MaxOffset;
        float negOvY = win.InspectorOverlapRowTopScreenY(0) - 4f;
        check.Expect(win.SelectedUid == "ws:1001" && negOvY >= win.InspectorCol.Y && negOvY < win.InspectorCol.Y + win.InspectorCol.H,
            "Inspector negative-rel gap above Overlaps[0] is within column bounds");
        win.MouseDown(win.InspectorCol.X + 20f, negOvY); win.MouseUp();
        check.Expect(win.SelectedUid == "ws:1001" && !win.ConflictDrop.Open,
            "clicking negative-rel gap above Inspector Overlaps[0] does not hit row 0");

        check.Expect(WorkshopWindow.TrimLastRune("a\U0001F600") == "a" && WorkshopWindow.TrimLastRune("\U0001F600") == "",
            "TrimLastRune removes full surrogate pair cleanly");
        string sanitizedFit = WorkshopWindow.SanitizeSingleLinePaste("  /tmp/\r\nfoo\t\U0001F600  ", 10);
        string sanitizedClip = WorkshopWindow.SanitizeSingleLinePaste("  /tmp/\r\nfoo\t\U0001F600  ", 9);
        check.Expect(sanitizedFit == "/tmp/foo\U0001F600" && sanitizedClip == "/tmp/foo",
            $"SanitizeSingleLinePaste strips control chars and preserves surrogate pairs (fit='{sanitizedFit}', clip='{sanitizedClip}')");
        win.Close();

        // Single-placement detached tile hot-reload preserves live tile without TileBuild.Forget dropping it.
        TileBuild.Attach(log);
        DrawRecipe.Attach();
        IModelSource? prevModelSrc = ModelCache.Source;
        DbId scScene = SceneDb.Scenes.Alloc();
        ModelDef v1 = MakeSelfCheckTileModel("cx_sc_hot_tile", 0f);
        ModelDef v2 = MakeSelfCheckTileModel("cx_sc_hot_tile", 2f);
        try
        {
            var src = new SelfCheckTileSource();
            src.Models["cx_sc_hot_tile"] = v1;
            ModelCache.SetSource(src);
            TileBuild.ResetAll();
            TileBuild.BorderWindow(false);
            TileBuild.InitGrid(scScene, 4, 4, 0, 10f);
            TileBuild.SetTileset(5f);

            int t = TileBuild.Place(scScene, ModelCache.Acquire("cx_sc_hot_tile")!, TileBuild.CellPos(1, 1, 0), 0, 0);
            ModelCache.Release(v1); // release Acquire ref so only TileBuild.Hold remains
            check.Expect(t >= 0 && TileBuild.Placements == 1, $"self-check tile placed cleanly (t={t}, placements={TileBuild.Placements})");
            SceneDb.TileFade[t] = 0.65f;
            SceneDb.TileReveal[t] = 0.4f;

            ModelCache.Invalidate("cx_sc_hot_tile");
            src.Models["cx_sc_hot_tile"] = v2;
            int swapped = ModelHotReload.Reload(new[] { "cx_sc_hot_tile" });
            check.Expect(swapped == 1 && SceneDb.Tiles.LiveAt(t) && ReferenceEquals(SceneDb.TileModel[t], v2) && TileBuild.Placements == 1,
                $"TileBuild.HotReloadModel swaps single detached tile in-place without destroying it (swapped={swapped}, live={SceneDb.Tiles.LiveAt(t)}, placements={TileBuild.Placements})");
            DbId obj = SceneDb.TileObj[t];
            int firstP = SceneDb.Objects.Valid(obj) ? SceneDb.ObjPartFirst[obj.Index] : -1;
            int partCount = SceneDb.Objects.Valid(obj) ? SceneDb.ObjPartCount[obj.Index] : 0;
            int fadeParts = 0;
            bool allPartsOk = firstP >= 0 && partCount > 0;
            for (int pk = firstP; pk < firstP + partCount; pk++)
            {
                bool isFade = SceneDb.PartMtl[pk].TileFade == 1;
                if (isFade) fadeParts++;
                float expectedFade = isFade ? 0.65f : 1f;
                if (MathF.Abs(SceneDb.PartFade[pk] - expectedFade) >= 1e-4f || MathF.Abs(SceneDb.PartReveal[pk] - 0.4f) >= 1e-4f)
                    allPartsOk = false;
            }
            check.Expect(fadeParts >= 1 && allPartsOk,
                "TileBuild.HotReloadModel preserves tile fade and fog reveal on rebuilt parts");
        }
        finally
        {
            TileBuild.ResetAll();
            DrawRecipe.Forget(v1);
            DrawRecipe.Forget(v2);
            TileBuild.Forget(v1);
            TileBuild.Forget(v2);
            ModelCache.Clear();
            ModelCache.SetSource(prevModelSrc);
            MeshArena.FrameEdgeForCheck();
            DbInputs.Reset();
            SceneDb.Scenes.Free(scScene);
            SceneDb.Parts.TakeDirty();
            SceneDb.Objects.TakeDirty();
            SceneDb.Tiles.TakeDirty();
        }

        log.Info(check.Ok ? "WorkshopService.SelfCheck: passed" : "WorkshopService.SelfCheck: FAILED");
    }

    private sealed class SelfCheckTileSource : IModelSource
    {
        public readonly Dictionary<string, ModelDef> Models = new(StringComparer.OrdinalIgnoreCase);
        public object? Locate(string resref, out string? why)
        {
            bool have = Models.ContainsKey(resref);
            why = have ? null : "not in fixture";
            return have ? resref : null;
        }
        public ModelDef? Parse(object token, out string? why)
        {
            why = null;
            return Models[(string)token];
        }
    }

    private static ModelDef MakeSelfCheckTileModel(string name, float zOffset)
    {
        var mesh = new MeshDef
        {
            Positions = new[]
            {
                new Vector3(-5f, -5f, zOffset),
                new Vector3(5f, -5f, zOffset),
                new Vector3(5f, 5f, zOffset),
                new Vector3(-5f, 5f, zOffset),
            },
            Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
            Indices = new uint[] { 0, 1, 2, 0, 2, 3 },
            Textures = new[] { "cx_sc_tile_tex", "", "", "" },
            TileFade = 1,
            BMin = new Vector3(-5f, -5f, zOffset),
            BMax = new Vector3(5f, 5f, zOffset),
            Average = new Vector3(0f, 0f, zOffset),
            Radius = 7.1f,
        };
        mesh.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY };
        var root = new NodeDef { Name = name, Index = 0, Parent = -1, Kind = NodeKind.Dummy, Children = new[] { 1 } };
        var child = new NodeDef { Name = "floor0", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = mesh };
        var model = new ModelDef
        {
            Name = name,
            Classification = 2,
            Nodes = new[] { root, child },
            BMin = mesh.BMin,
            BMax = mesh.BMax,
        };
        model.NodeByName[root.Name] = 0;
        model.NodeByName[child.Name] = 1;
        return model;
    }
}
